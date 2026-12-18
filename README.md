# magic-name

Rename an Apple Magic accessory from Linux, in the accessory itself.

```console
sudo magic-name set "Magic Trackpad (Kris)"
```

The new name travels with the device. Computers, phones, and tablets will see
it after reconnecting, instead of the change being limited to one Linux
installation.

`magic-name` safely auto-detects compatible Magic Mouse, Magic Keyboard, and
Magic Trackpad models. If an accessory appears in `magic-name devices`, its
hardware-name report is supported.

## Install

Install directly from GitHub:

```console
cargo install --git https://github.com/kristofferR/magic-name
```

Or build from a checkout:

```console
cargo build --release
sudo install -Dm755 target/release/magic-name /usr/local/bin/magic-name
```

`magic-name` is Linux-only. The accessory must be paired and connected over
Bluetooth.

## Use

List compatible connected devices:

```console
magic-name devices
```

Read or change the name stored in the accessory:

```console
sudo magic-name get
sudo magic-name set "Magic Trackpad (Kris)"
```

If several compatible devices are connected, select one from the `devices`
output:

```console
sudo magic-name get --device /dev/hidraw11
sudo magic-name set --device /dev/hidraw11 "Magic Trackpad (Kris)"
```

Access to `/dev/hidraw*` varies by distribution and is often root-only.
`devices` does not open the device node, so it normally works without `sudo`.

Names must be valid UTF-8, contain no NUL bytes, and fit within 64 bytes.

## What to expect

The accessory may disconnect when its name changes. Reconnect it normally. On
the tested trackpad, BlueZ learned the new hardware name after one
disconnect/reconnect cycle.

Bluetooth hosts cache names. A host may continue showing an old name until the
accessory reconnects or the host refreshes its device information. A local
alias can also keep hiding the hardware name.

Some models accept a new name but cannot report the current one. The original
Magic Trackpad acknowledges name reads without returning data, so `get` fails
after a few seconds and `set` writes the name without showing the previous
one. `bluetoothctl info` shows the new name after the accessory reconnects.

## Compatibility

Support is based on the accessory's HID capabilities, not a fixed product
list. This covers both Apple vendor IDs used by Bluetooth Magic accessories:
`05ac` on first-generation devices and `004c` on newer Lightning and USB-C
devices. A device is only listed when its descriptor contains the complete
64-byte hardware-name feature report.

Current validation:

| Accessory | Bluetooth ID | Validation |
| --- | --- | --- |
| Magic Trackpad 2, Lightning (A1535) | `004c:0265` | Renaming tested on hardware |
| Magic Trackpad 1 (A1339) | `05ac:030e` | Renaming tested on hardware; name cannot be read |
| Magic Mouse 2, Lightning | `004c:0269` | Linux kernel HID descriptor verified |
| Magic Keyboard 2021 | `004c:029c` | Public HID descriptor verified |

Magic Mouse, other Magic Keyboard and Trackpad generations, and USB-C models
are accepted through the same capability check. They have not all been tested
on physical hardware, so reports from more models are welcome.

## Hardware name vs. BlueZ alias

BlueZ exposes both a remote `Name` and a local, writable `Alias`. Changing the
alias only affects the current Linux installation.

`magic-name` changes the name reported by the accessory itself. It does not
change or clear a BlueZ alias, so your Bluetooth manager can still display a
different local label if you configured one.

## How it works

The tested trackpad exposes its name in Apple vendor feature report `0x55`.
Its HID descriptor allocates 64 data bytes to that report. `magic-name` reads
and writes the complete 65-byte, zero-padded report through Linux's standard
`HIDIOCGFEATURE` and `HIDIOCSFEATURE` hidraw ioctls.

Before opening a device, discovery checks that:

1. it is a Bluetooth HID device;
2. its vendor ID is one Apple uses for Bluetooth HID, `0x05ac` or `0x004c`;
3. its report descriptor declares usage `0x55` on Apple vendor page `0xff02`;
4. report `0x55` is a feature report with 64 eight-bit fields.

Devices that fail any check are ignored. The executable has no crate or runtime
dependencies.

## Safety and limitations

- `get` only reads the name report.
- `set` writes only report `0x55` after validating the name and device.
- The name report is reverse-engineered behavior, not a documented Apple API.
- USB operation is intentionally excluded and has not been tested.

## References

- [Linux hidraw documentation](https://docs.kernel.org/hid/hidraw.html) covers
  `/dev/hidraw*`, feature-report ioctls, and the report-ID-first buffer format.
- [Linux HID device IDs](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-ids.h)
  defines both Apple vendor IDs and current Magic Mouse, Keyboard, and Trackpad
  product IDs.
- [Linux `hid-magicmouse` driver](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-magicmouse.c)
  maps the two vendor IDs across original, Lightning, and USB-C devices and
  documents that a personalized trackpad name is reported over Bluetooth.
- [Magic Trackpad 1 HID capture](https://github.com/ruundii/bthidhub/issues/31)
  contains its complete report descriptor, including the name feature.
- [Magic Keyboard 2021 HID descriptor](https://gist.github.com/xloc/9f1ecca90ca29a9039c2a2468af70763)
  declares the same name feature.
- [Magic Mouse 2 HID descriptor](https://lists.openwall.net/linux-kernel/2021/03/27/278)
  contains the same name feature in a Linux kernel patch.
- [Magic Utilities device configuration](https://www.magicutilities.net/magic-trackpad/help/device-config)
  independently documents that the Bluetooth name is stored in the accessory
  and persists across computers.
- [BlueZ Device API](https://github.com/bluez/bluez/blob/master/doc/org.bluez.Device.rst)
  defines the remote name and local alias behavior.

## License

MIT
