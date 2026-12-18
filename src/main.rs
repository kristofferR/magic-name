mod device;
mod hidraw;

#[cfg(not(target_os = "linux"))]
compile_error!("magic-name requires Linux hidraw support");

use device::Device;
use std::env;
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::PathBuf;

const NAME_REPORT_ID: u8 = 0x55;
const NAME_REPORT_CAPACITY: usize = 65;
const MAX_NAME_BYTES: usize = NAME_REPORT_CAPACITY - 1;
const EIO: i32 = 5;

fn main() {
    if let Err(error) = run(env::args_os().skip(1).collect()) {
        eprintln!("magic-name: {error}");
        std::process::exit(1);
    }
}

fn run(arguments: Vec<OsString>) -> Result<(), String> {
    let command = parse_arguments(arguments)?;

    match command {
        Command::Help => print_help(),
        Command::Version => println!("magic-name {}", env!("CARGO_PKG_VERSION")),
        Command::Devices => list_devices()?,
        Command::Get { device } => {
            let device = select_device(device)?;
            let file = open_device(&device)?;
            let name = read_name(&file).map_err(|error| read_error(&device, error))?;
            println!("{name}");
        }
        Command::Set { device, name } => {
            validate_name(&name)?;
            let device = select_device(device)?;
            // One open file keeps the write on the same device even if the read times
            // out and the hidraw number is reused. The previous name is informational:
            // some models accept writes but never answer reads.
            let file = open_device(&device)?;
            let previous = read_name(&file).ok();
            write_name(&file, &name).map_err(|error| device_error(&device, error))?;
            match previous {
                Some(previous) => println!("Renamed {previous:?} to {name:?}."),
                None => println!("Set name to {name:?}; the previous name could not be read."),
            }
        }
    }

    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Help,
    Version,
    Devices,
    Get {
        device: Option<PathBuf>,
    },
    Set {
        device: Option<PathBuf>,
        name: String,
    },
}

fn parse_arguments(arguments: Vec<OsString>) -> Result<Command, String> {
    let Some(command) = arguments.first().and_then(|value| value.to_str()) else {
        return Ok(Command::Help);
    };

    match command {
        "help" | "--help" | "-h" => Ok(Command::Help),
        "--version" | "-V" => Ok(Command::Version),
        "devices" if arguments.len() == 1 => Ok(Command::Devices),
        "get" => {
            let (device, positional) = parse_device_option(&arguments[1..])?;
            if !positional.is_empty() {
                return Err("get does not accept positional arguments".to_owned());
            }
            Ok(Command::Get { device })
        }
        "set" => {
            let (device, positional) = parse_device_option(&arguments[1..])?;
            if positional.len() != 1 {
                return Err("set requires exactly one name".to_owned());
            }
            let name = positional[0]
                .to_str()
                .ok_or_else(|| "name must be valid UTF-8".to_owned())?
                .to_owned();
            Ok(Command::Set { device, name })
        }
        "devices" => Err("devices does not accept arguments".to_owned()),
        _ => Err(format!(
            "unknown command {command:?}; run `magic-name help`"
        )),
    }
}

fn parse_device_option(arguments: &[OsString]) -> Result<(Option<PathBuf>, Vec<OsString>), String> {
    let mut device = None;
    let mut positional = Vec::new();
    let mut index = 0;

    while index < arguments.len() {
        match arguments[index].to_str() {
            Some("--device") | Some("-d") => {
                let path = arguments
                    .get(index + 1)
                    .ok_or_else(|| "--device requires a path".to_owned())?;
                if device.replace(PathBuf::from(path)).is_some() {
                    return Err("--device can only be specified once".to_owned());
                }
                index += 2;
            }
            Some(value) if value.starts_with('-') => {
                return Err(format!("unknown option {value:?}"));
            }
            _ => {
                positional.push(arguments[index].clone());
                index += 1;
            }
        }
    }

    Ok((device, positional))
}

fn list_devices() -> Result<(), String> {
    let devices =
        device::discover().map_err(|error| format!("device discovery failed: {error}"))?;
    if devices.is_empty() {
        println!("No compatible connected devices found.");
        return Ok(());
    }

    for device in devices {
        println!(
            "{}\t{}\t{}\tPID {:04x}",
            device.path.display(),
            device.address,
            device.name,
            device.product_id
        );
    }
    Ok(())
}

fn select_device(path: Option<PathBuf>) -> Result<Device, String> {
    if let Some(path) = path {
        return device::inspect_path(&path).map_err(|error| error.to_string());
    }

    let mut devices =
        device::discover().map_err(|error| format!("device discovery failed: {error}"))?;
    match devices.len() {
        0 => Err("no compatible connected devices found".to_owned()),
        1 => Ok(devices.remove(0)),
        count => Err(format!(
            "found {count} compatible devices; select one with --device"
        )),
    }
}

fn read_name(file: &File) -> io::Result<String> {
    let report = hidraw::get_feature(file, NAME_REPORT_ID, NAME_REPORT_CAPACITY)?;
    decode_name_report(&report)
}

fn write_name(file: &File, name: &str) -> io::Result<()> {
    let mut report = encode_name_report(name);
    hidraw::set_feature(file, &mut report)
}

fn encode_name_report(name: &str) -> [u8; NAME_REPORT_CAPACITY] {
    let mut report = [0; NAME_REPORT_CAPACITY];
    report[0] = NAME_REPORT_ID;
    let end = 1 + name.len();
    report[1..end].copy_from_slice(name.as_bytes());
    report
}

fn open_device(device: &Device) -> Result<File, String> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(&device.path)
        .map_err(|error| device_error(device, error))
}

fn decode_name_report(report: &[u8]) -> io::Result<String> {
    if report.first() != Some(&NAME_REPORT_ID) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "device returned an unexpected report ID",
        ));
    }

    let end = report[1..]
        .iter()
        .position(|byte| *byte == 0)
        .map_or(report.len(), |position| position + 1);
    String::from_utf8(report[1..end].to_vec())
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("name cannot be empty".to_owned());
    }
    if name.as_bytes().contains(&0) {
        return Err("name cannot contain a NUL byte".to_owned());
    }
    if name.len() > MAX_NAME_BYTES {
        return Err(format!(
            "name is {} bytes; the maximum is {MAX_NAME_BYTES}",
            name.len()
        ));
    }
    Ok(())
}

fn device_error(device: &Device, error: io::Error) -> String {
    if error.kind() == io::ErrorKind::PermissionDenied {
        format!(
            "cannot access {}; try running this command with sudo",
            device.path.display()
        )
    } else {
        format!("{}: {error}", device.path.display())
    }
}

fn read_error(device: &Device, error: io::Error) -> String {
    // BlueZ and uhid report every failed or unanswered GET_REPORT as EIO.
    if error.raw_os_error() != Some(EIO) {
        return device_error(device, error);
    }
    format!(
        "{}: {error}. The device did not return its name. Some models, such as the \
         original Magic Trackpad, can be renamed but cannot report their name; \
         `bluetoothctl info {}` shows it after the accessory reconnects",
        device.path.display(),
        device.address
    )
}

fn print_help() {
    println!(
        "Rename Apple Magic accessories from Linux.\n\n\
         Usage:\n  \
           magic-name devices\n  \
           magic-name get [--device /dev/hidrawN]\n  \
           magic-name set [--device /dev/hidrawN] <name>\n\n\
         Commands:\n  \
           devices    List compatible connected devices\n  \
           get        Read the name stored in the device\n  \
           set        Write a persistent Bluetooth name\n\n\
         Reading and writing hidraw devices commonly requires sudo."
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_set_with_device_after_name() {
        assert_eq!(
            parse_arguments(vec![
                "set".into(),
                "Magic Trackpad (Kris)".into(),
                "--device".into(),
                "/dev/hidraw11".into(),
            ]),
            Ok(Command::Set {
                device: Some("/dev/hidraw11".into()),
                name: "Magic Trackpad (Kris)".to_owned(),
            })
        );
    }

    #[test]
    fn validates_name_length_in_bytes() {
        assert!(validate_name(&"ø".repeat(32)).is_ok());
        assert!(validate_name(&"ø".repeat(33)).is_err());
    }

    #[test]
    fn decodes_name_report() {
        assert_eq!(
            decode_name_report(b"\x55William Magic Trackpad\0ignored").unwrap(),
            "William Magic Trackpad"
        );
    }

    #[test]
    fn encodes_fixed_size_name_report() {
        let report = encode_name_report("Magic Trackpad");

        assert_eq!(report.len(), 65);
        assert_eq!(&report[..16], b"\x55Magic Trackpad\0");
        assert!(report[16..].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn explains_unanswered_name_reads_only() {
        let device = Device {
            path: "/dev/hidraw9".into(),
            name: "Magic Trackpad".to_owned(),
            address: "aa:bb:cc:dd:ee:ff".to_owned(),
            product_id: 0x030e,
        };

        assert!(
            read_error(&device, io::Error::from_raw_os_error(EIO))
                .contains("`bluetoothctl info aa:bb:cc:dd:ee:ff`")
        );
        assert_eq!(
            read_error(&device, io::Error::from(io::ErrorKind::PermissionDenied)),
            device_error(&device, io::Error::from(io::ErrorKind::PermissionDenied))
        );
    }

    #[test]
    fn encodes_name_at_maximum_size() {
        let name = "x".repeat(MAX_NAME_BYTES);
        let report = encode_name_report(&name);

        assert_eq!(report[0], NAME_REPORT_ID);
        assert_eq!(&report[1..], name.as_bytes());
    }
}
