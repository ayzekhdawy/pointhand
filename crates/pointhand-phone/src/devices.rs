// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! `adb devices -l`.

use serde::Serialize;

/// One phone adb sees.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Device {
    pub serial: String,
    /// device, unauthorized, offline, no permissions, recovery, sideload…
    pub state: String,
    pub model: String,
    pub product: String,
    pub device: String,
    /// Connected over Wi-Fi (host:port or a Wireless debugging mDNS name).
    pub wireless: bool,
    /// An Android emulator.
    pub emulator: bool,
}

impl Device {
    /// Connected and authorised: commands can run on it.
    pub fn ready(&self) -> bool {
        self.state == "device"
    }
    /// A readable name: the model with spaces, else the serial.
    pub fn name(&self) -> String {
        if self.model.is_empty() {
            self.serial.clone()
        } else {
            self.model.replace('_', " ")
        }
    }
}

/// Parses `adb devices -l`, skipping the header and daemon messages.
pub fn parse_devices(text: &str) -> Vec<Device> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('*') || line.starts_with("List of devices") {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(serial) = parts.next() else { continue };
        let rest: Vec<&str> = parts.collect();
        if rest.is_empty() {
            continue;
        }
        // "no permissions" is two words, followed by a hint in parentheses.
        let (state, fields) = if rest[0] == "no" && rest.get(1) == Some(&"permissions") {
            ("no permissions".to_string(), &rest[2..])
        } else {
            (rest[0].to_string(), &rest[1..])
        };
        let mut d = Device {
            serial: serial.to_string(),
            state,
            wireless: serial.contains(':') || serial.contains("._adb-tls-"),
            emulator: serial.starts_with("emulator-"),
            ..Default::default()
        };
        for f in fields {
            if let Some((k, v)) = f.split_once(':') {
                match k {
                    "model" => d.model = v.to_string(),
                    "product" => d.product = v.to_string(),
                    "device" => d.device = v.to_string(),
                    _ => {}
                }
            }
        }
        out.push(d);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "* daemon not running; starting now at tcp:5037
* daemon started successfully
List of devices attached
R58M12ABCDE            device usb:1-1 product:beyond1lteeea model:SM_G973F device:beyond1 transport_id:3
192.168.1.20:5555      device product:panther model:Pixel_7 device:panther transport_id:4
emulator-5554          unauthorized transport_id:1
adb-2B0A-x._adb-tls-connect._tcp device product:a model:Redmi_Note_12 device:tapas transport_id:5
0123456789ABCDEF       no permissions (missing udev rules?); see [http://developer.android.com/tools/device.html] usb:1-2 transport_id:6

";

    #[test]
    fn parses_usb_wifi_mdns_emulator_and_states() {
        let d = parse_devices(SAMPLE);
        assert_eq!(d.len(), 5);
        assert_eq!(d[0].serial, "R58M12ABCDE");
        assert!(d[0].ready() && !d[0].wireless);
        assert_eq!(d[0].name(), "SM G973F");
        assert!(d[1].wireless && d[1].ready());
        assert_eq!(d[2].state, "unauthorized");
        assert!(d[2].emulator && !d[2].ready());
        assert!(d[3].wireless);
        assert_eq!(d[3].model, "Redmi_Note_12");
        assert_eq!(d[4].state, "no permissions");
    }

    #[test]
    fn empty_list() {
        assert!(parse_devices("List of devices attached\n\n").is_empty());
    }
}
