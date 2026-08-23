use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const SYSFS_HIDRAW: &str = "/sys/class/hidraw";
const APPLE_BLUETOOTH_VENDOR: u32 = 0x004c;
const BLUETOOTH_BUS: u32 = 0x0005;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub path: PathBuf,
    pub name: String,
    pub address: String,
    pub product_id: u32,
}

pub fn discover() -> io::Result<Vec<Device>> {
    discover_in(Path::new(SYSFS_HIDRAW), Path::new("/dev"))
}

pub fn inspect_path(path: &Path) -> io::Result<Device> {
    let file_name = path.file_name().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "device path has no file name")
    })?;
    inspect(
        &Path::new(SYSFS_HIDRAW).join(file_name),
        &Path::new("/dev").join(file_name),
    )?
    .ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "{} is not a supported Apple Bluetooth HID device",
                path.display()
            ),
        )
    })
}

fn discover_in(sysfs_root: &Path, dev_root: &Path) -> io::Result<Vec<Device>> {
    let mut devices = Vec::new();

    for entry in fs::read_dir(sysfs_root)? {
        let entry = entry?;
        let device_path = dev_root.join(entry.file_name());
        if let Some(device) = inspect(&entry.path(), &device_path)? {
            devices.push(device);
        }
    }

    devices.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(devices)
}

fn inspect(sysfs_entry: &Path, device_path: &Path) -> io::Result<Option<Device>> {
    let hid = sysfs_entry.join("device");
    let properties = parse_uevent(&fs::read_to_string(hid.join("uevent"))?);
    let Some(id) = properties
        .get("HID_ID")
        .and_then(|value| parse_hid_id(value))
    else {
        return Ok(None);
    };

    if id.bus != BLUETOOTH_BUS || id.vendor != APPLE_BLUETOOTH_VENDOR {
        return Ok(None);
    }

    let descriptor = fs::read(hid.join("report_descriptor"))?;
    if !supports_name_report(&descriptor) {
        return Ok(None);
    }

    Ok(Some(Device {
        path: device_path.to_path_buf(),
        name: properties
            .get("HID_NAME")
            .cloned()
            .unwrap_or_else(|| "Apple Magic accessory".to_owned()),
        address: properties.get("HID_UNIQ").cloned().unwrap_or_default(),
        product_id: id.product,
    }))
}

#[derive(Debug, PartialEq, Eq)]
struct HidId {
    bus: u32,
    vendor: u32,
    product: u32,
}

fn parse_hid_id(value: &str) -> Option<HidId> {
    let mut fields = value.split(':');
    let id = HidId {
        bus: u32::from_str_radix(fields.next()?, 16).ok()?,
        vendor: u32::from_str_radix(fields.next()?, 16).ok()?,
        product: u32::from_str_radix(fields.next()?, 16).ok()?,
    };
    fields.next().is_none().then_some(id)
}

fn parse_uevent(contents: &str) -> std::collections::HashMap<String, String> {
    contents
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

fn supports_name_report(descriptor: &[u8]) -> bool {
    descriptor
        .windows(6)
        .any(|items| items == [0x06, 0x02, 0xff, 0x09, 0x55, 0x85])
        && descriptor.windows(2).any(|items| items == [0x85, 0x55])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    const TRACKPAD_DESCRIPTOR: &[u8] = &[
        0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0x06, 0x02, 0xff, 0x09, 0x55, 0x85, 0x55, 0x15, 0x00,
        0x26, 0xff, 0x00, 0x75, 0x08, 0x95, 0x40, 0xb1, 0xa2, 0xc0,
    ];

    #[test]
    fn parses_hid_id() {
        assert_eq!(
            parse_hid_id("0005:0000004C:00000265"),
            Some(HidId {
                bus: 5,
                vendor: 0x4c,
                product: 0x265,
            })
        );
        assert_eq!(parse_hid_id("not-an-id"), None);
    }

    #[test]
    fn recognizes_name_report() {
        assert!(supports_name_report(TRACKPAD_DESCRIPTOR));
        assert!(!supports_name_report(&[0x85, 0x54]));
    }

    #[test]
    fn discovers_supported_devices_only() {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("magic-name-{suffix}"));
        let sysfs = root.join("sys");
        let dev = root.join("dev");
        fs::create_dir_all(&dev).unwrap();

        write_fixture(
            &sysfs,
            "hidraw2",
            "0005:0000004C:00000265",
            TRACKPAD_DESCRIPTOR,
        );
        write_fixture(
            &sysfs,
            "hidraw3",
            "0005:00000001:00000002",
            TRACKPAD_DESCRIPTOR,
        );

        let devices = discover_in(&sysfs, &dev).unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].path, dev.join("hidraw2"));
        assert_eq!(devices[0].name, "William Magic Trackpad");
        assert_eq!(devices[0].address, "bc:d0:74:ba:7b:f5");

        fs::remove_dir_all(root).unwrap();
    }

    fn write_fixture(root: &Path, name: &str, hid_id: &str, descriptor: &[u8]) {
        let device = root.join(name).join("device");
        fs::create_dir_all(&device).unwrap();
        fs::write(
            device.join("uevent"),
            format!(
                "HID_ID={hid_id}\nHID_NAME=William Magic Trackpad\nHID_UNIQ=bc:d0:74:ba:7b:f5\n"
            ),
        )
        .unwrap();
        fs::write(device.join("report_descriptor"), descriptor).unwrap();
    }
}
