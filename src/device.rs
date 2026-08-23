use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const SYSFS_HIDRAW: &str = "/sys/class/hidraw";
const APPLE_BLUETOOTH_VENDOR: u32 = 0x004c;
// First-generation Apple Bluetooth accessories use Apple's USB vendor ID.
const APPLE_USB_VENDOR: u32 = 0x05ac;
const BLUETOOTH_BUS: u32 = 0x0005;

const NAME_USAGE_PAGE: u32 = 0xff02;
const NAME_USAGE: u32 = 0x55;
const NAME_REPORT_ID: u32 = 0x55;
const NAME_REPORT_SIZE: u32 = 8;
const NAME_REPORT_COUNT: u32 = 64;
const NAME_REPORT_BITS: u64 = (NAME_REPORT_SIZE as u64) * (NAME_REPORT_COUNT as u64);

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

    if id.bus != BLUETOOTH_BUS || !matches!(id.vendor, APPLE_BLUETOOTH_VENDOR | APPLE_USB_VENDOR) {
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

#[derive(Clone, Copy, Default)]
struct GlobalItems {
    usage_page: u32,
    report_size: u32,
    report_id: u32,
    report_count: u32,
}

#[derive(Default)]
struct LocalItems {
    usages: Vec<(u32, u32)>,
    has_usage_range: bool,
}

fn supports_name_report(descriptor: &[u8]) -> bool {
    let mut index = 0;
    let mut globals = GlobalItems::default();
    let mut global_stack = Vec::new();
    let mut locals = LocalItems::default();
    let mut name_report_bits: u64 = 0;
    let mut has_name_field = false;

    while index < descriptor.len() {
        let prefix = descriptor[index];
        index += 1;

        if prefix == 0xfe {
            let Some(header) = descriptor.get(index..index + 2) else {
                return false;
            };
            let data_size = usize::from(header[0]);
            index += 2;
            let Some(end) = index.checked_add(data_size) else {
                return false;
            };
            if end > descriptor.len() {
                return false;
            }
            index = end;
            continue;
        }

        let data_size = match prefix & 0x03 {
            0 => 0,
            1 => 1,
            2 => 2,
            3 => 4,
            _ => unreachable!(),
        };
        let Some(data) = descriptor.get(index..index + data_size) else {
            return false;
        };
        index += data_size;

        let value = data.iter().enumerate().fold(0, |value, (shift, byte)| {
            value | (u32::from(*byte) << (shift * 8))
        });
        let item_type = (prefix >> 2) & 0x03;
        let tag = prefix >> 4;

        match (item_type, tag) {
            (0, 0x0b) => {
                if globals.report_id == NAME_REPORT_ID {
                    let Some(field_bits) =
                        u64::from(globals.report_size).checked_mul(u64::from(globals.report_count))
                    else {
                        return false;
                    };
                    let Some(total_bits) = name_report_bits.checked_add(field_bits) else {
                        return false;
                    };
                    name_report_bits = total_bits;

                    has_name_field |= globals.report_size == NAME_REPORT_SIZE
                        && globals.report_count == NAME_REPORT_COUNT
                        && value & 0x03 == 0x02
                        && !locals.has_usage_range
                        && locals.usages.as_slice() == [(NAME_USAGE_PAGE, NAME_USAGE)];
                }
                locals = LocalItems::default();
            }
            (0, _) => locals = LocalItems::default(),
            (1, 0x00) => globals.usage_page = value,
            (1, 0x07) => globals.report_size = value,
            (1, 0x08) => globals.report_id = value,
            (1, 0x09) => globals.report_count = value,
            (1, 0x0a) => global_stack.push(globals),
            (1, 0x0b) => {
                let Some(previous) = global_stack.pop() else {
                    return false;
                };
                globals = previous;
            }
            (2, 0x00) => {
                let (usage_page, usage) = if data_size == 4 {
                    (value >> 16, value & u32::from(u16::MAX))
                } else {
                    (globals.usage_page, value)
                };
                locals.usages.push((usage_page, usage));
            }
            (2, 0x01 | 0x02) => locals.has_usage_range = true,
            _ => {}
        }
    }

    has_name_field && name_report_bits == NAME_REPORT_BITS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    const NAME_REPORT_DESCRIPTOR: &[u8] = &[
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
        assert!(supports_name_report(NAME_REPORT_DESCRIPTOR));

        // The relevant items may be separated or ordered differently.
        assert!(supports_name_report(&[
            0x06, 0x02, 0xff, // Usage Page (Vendor 0xff02)
            0x85, 0x55, // Report ID (0x55)
            0x75, 0x08, // Report Size (8)
            0x95, 0x40, // Report Count (64)
            0x09, 0x55, // Usage (0x55)
            0xb1, 0xa2, // Feature
        ]));
    }

    #[test]
    fn rejects_lookalike_and_malformed_reports() {
        assert!(!supports_name_report(&[
            0x06, 0x02, 0xff, 0x09, 0x55, 0x85, 0x55, 0x75, 0x08, 0x95, 0x3f, 0xb1, 0xa2,
        ]));
        assert!(!supports_name_report(&[
            0x06, 0x02, 0xff, 0x09, 0x55, 0x81, 0x02, 0x85, 0x55, 0x75, 0x08, 0x95, 0x40, 0xb1,
            0xa2,
        ]));
        assert!(!supports_name_report(&[
            0x06, 0x02, 0xff, 0x09, 0x55, 0x85, 0x55, 0x75, 0x08, 0x95, 0x40, 0xb1, 0x01,
        ]));
        assert!(!supports_name_report(&[
            0x06, 0x02, 0xff, // Usage Page (Vendor 0xff02)
            0x0b, 0x55, 0x00, 0x00, 0x00, // Extended Usage (Generic Desktop:0x55)
            0x85, 0x55, 0x75, 0x08, 0x95, 0x40, 0xb1, 0xa2,
        ]));
        assert!(!supports_name_report(&[
            0x06, 0x02, 0xff, 0x09, 0x55, 0x09, 0x56, // Two assigned usages
            0x85, 0x55, 0x75, 0x08, 0x95, 0x40, 0xb1, 0xa2,
        ]));
        assert!(!supports_name_report(&[
            0x06, 0x02, 0xff, 0x09, 0x55, 0x85, 0x55, 0x75, 0x08, 0x95, 0x40, 0xb1, 0xa2, 0x09,
            0x56, 0x95, 0x01, 0xb1, 0x03, // Extra constant byte in report 0x55
        ]));
        assert!(!supports_name_report(&[0x06, 0x02]));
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
            NAME_REPORT_DESCRIPTOR,
        );
        write_fixture(
            &sysfs,
            "hidraw3",
            "0005:000005AC:0000030E",
            NAME_REPORT_DESCRIPTOR,
        );
        write_fixture(
            &sysfs,
            "hidraw4",
            "0005:00000001:00000002",
            NAME_REPORT_DESCRIPTOR,
        );
        write_fixture(
            &sysfs,
            "hidraw5",
            "0003:000005AC:0000030E",
            NAME_REPORT_DESCRIPTOR,
        );

        let devices = discover_in(&sysfs, &dev).unwrap();
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].path, dev.join("hidraw2"));
        assert_eq!(devices[0].product_id, 0x0265);
        assert_eq!(devices[0].name, "William Magic Trackpad");
        assert_eq!(devices[0].address, "bc:d0:74:ba:7b:f5");
        assert_eq!(devices[1].path, dev.join("hidraw3"));
        assert_eq!(devices[1].product_id, 0x030e);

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
