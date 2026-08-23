# magic-name

Rename an Apple Magic accessory from Linux, in the accessory itself.

```console
sudo magic-name set "Magic Trackpad (Kris)"
```

The new name travels with the device. Computers, phones, and tablets will see
it after reconnecting, instead of the change being limited to one Linux
installation.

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

## Compatibility

Tested on a Lightning Magic Trackpad 2 (A1535, Bluetooth product ID `0265`).
Reading feature report `0x55` returned its existing name, writing the same
report stored a replacement, and BlueZ received the replacement after
reconnecting.

Other Magic Trackpad, Magic Mouse, and Magic Keyboard models have not been
tested. `magic-name` detects the required report instead of relying on a model
list, so another accessory exposing the same protocol may work, but there is no
guarantee.

## Hardware name vs. BlueZ alias

BlueZ exposes both a remote `Name` and a local, writable `Alias`. Changing the
alias only affects the current Linux installation.

`magic-name` changes the name reported by the accessory itself. It does not
change or clear a BlueZ alias, so your Bluetooth manager can still display a
different local label if you configured one.

## How it works

The tested trackpad exposes its name in Apple vendor feature report `0x55`.
Its HID descriptor allocates 64 data bytes to that report. `magic-name` reads
and writes it through Linux's standard `HIDIOCGFEATURE` and `HIDIOCSFEATURE`
hidraw ioctls.

Before opening a device, discovery checks that:

1. it is a Bluetooth HID device;
2. its Bluetooth HID vendor ID is Apple's `0x004c`;
3. its report descriptor declares vendor feature report `0x55`.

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
  defines Apple's Bluetooth HID vendor ID and the Magic Trackpad 2 product ID.
- [Linux `hid-magicmouse` driver](https://github.com/torvalds/linux/blob/master/drivers/hid/hid-magicmouse.c)
  documents that a personalized trackpad name is reported over Bluetooth.
- [BlueZ Device API](https://github.com/bluez/bluez/blob/master/doc/org.bluez.Device.rst)
  defines the remote name and local alias behavior.

## License

MIT
