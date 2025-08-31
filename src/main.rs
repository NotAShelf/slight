mod cli;
mod device;
mod discovery;



use std::path::Path;
use std::process;
use std::time::Duration;

use once_cell::unsync::Lazy;

use crate::cli::{ActionList, SlightCommand, Value};
use crate::device::{Brightness, LedDevice};
use crate::discovery::{DeviceDetail};

const FAIL_FIND_DEFAULT_DEVICE: &str = "failed to find a default device";
const FAIL_R_MAX_BRIGHTNESS: &str = "failed to read max_brightness";
const FAIL_W_BRIGHTNESS: &str = "failed to write brightness";
const FAIL_R_BRIGHTNESS: &str = "failed to read brightness";
const CURRENT_BRIGHTNESS_GREATER: &str = "current brightness is greater than target, doing nothing";
const CURRENT_BRIGHTNESS_LESS: &str = "current brightness is less than target, doing nothing";

const DEFAULT_DEVICE_PATHS: &[&str; 2] = &["/sys/class/backlight", "/sys/class/leds"];

fn main() {
    let result = run();
    match result {
        Ok(()) => {}
        Err(e) => {
            eprintln!("Error: {}", e);
            process::exit(1);
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: SlightCommand = argh::from_env();

    // Validate arguments early
    if let Err(e) = args.validate() {
        return Err(Box::new(e));
    }

    let found_devices = Lazy::<Vec<DeviceDetail>>::new(find_devices);

    fn default_device(found: &[DeviceDetail]) -> Result<DeviceDetail, Box<dyn std::error::Error>> {
        found.first()
            .cloned()
            .ok_or_else(|| FAIL_FIND_DEFAULT_DEVICE.into())
    }

    let verbose = args.verbose;

    use cli::{Action::*, ActionDecrease, ActionGet, ActionIncrease, ActionSet};

    match args.command {
        List(ActionList { paths }) => {
            for device in found_devices.iter() {
                if paths {
                    println!("{}", device.path.display());
                } else {
                    println!("{}", device.name);
                }
            }
        }
        Get(ActionGet { percent }) => {
            let device_path = match args.device {
                Some(path) => path,
                None => default_device(&found_devices)?.path,
            };

            let device = LedDevice::new(device_path);
            let actual = device.brightness()
                .map_err(|e| format!("{}: {}", FAIL_R_BRIGHTNESS, e))?;

            if percent {
                let max = device.max_brightness()
                    .map_err(|e| format!("{}: {}", FAIL_R_MAX_BRIGHTNESS, e))?;
                let percent = ((actual as f32 / max as f32) * 100.0).round() as u32;
                println!("{}%", percent);
            } else {
                println!("{}", actual);
            }
        }
        Set(ActionSet {
            value,
            increase,
            decrease,
            duration,
        }) => {
            let device_path = match args.device {
                Some(path) => path,
                None => default_device(&found_devices)?.path,
            };

            let device = LedDevice::new(device_path);
            let current = device.brightness()
                .map_err(|e| format!("{}: {}", FAIL_R_BRIGHTNESS, e))?;
            let value = value_to_absolute(value, &device)?;

            if value == current {
                // No change needed
            } else if increase && value < current {
                if verbose {
                    println!("{}", CURRENT_BRIGHTNESS_GREATER);
                }
            } else if decrease && value > current {
                if verbose {
                    println!("{}", CURRENT_BRIGHTNESS_LESS);
                }
            } else {
                let max = device.max_brightness()
                    .map_err(|e| format!("{}: {}", FAIL_R_MAX_BRIGHTNESS, e))?;
                let duration = duration.map(|d| d.0 / max);
                set_brightness(value, &device, duration)?;
            }
        }
        Increase(ActionIncrease { amount, duration }) => {
            let device_path = match args.device {
                Some(path) => path,
                None => default_device(&found_devices)?.path,
            };

            let device = LedDevice::new(device_path);
            let delta = value_to_absolute(amount, &device)?;
            let current = device.brightness()
                .map_err(|e| format!("{}: {}", FAIL_R_BRIGHTNESS, e))?;
            let value = current.saturating_add(delta);
            let duration = duration.map(|d| d.0 / delta);
            set_brightness(value, &device, duration)?;
        }
        Decrease(ActionDecrease { amount, duration }) => {
            let device_path = match args.device {
                Some(path) => path,
                None => default_device(&found_devices)?.path,
            };

            let device = LedDevice::new(device_path);
            let delta = value_to_absolute(amount, &device)?;
            let current = device.brightness()
                .map_err(|e| format!("{}: {}", FAIL_R_BRIGHTNESS, e))?;
            let value = current.saturating_sub(delta);
            let duration = duration.map(|d| d.0 / delta);
            set_brightness(value, &device, duration)?;
        }
    }

    Ok(())
}

fn find_devices() -> Vec<DeviceDetail> {
    DEFAULT_DEVICE_PATHS
        .iter()
        .flat_map(|path| Path::new(path).read_dir())
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| DeviceDetail::try_from(entry.path()).ok())
        .collect()
}

fn value_to_absolute(value: Value, device: &dyn Brightness) -> Result<u32, Box<dyn std::error::Error>> {
    match value {
        Value::Absolute(value) => Ok(value),
        Value::Percent(percent) => {
            let max = device.max_brightness()
                .map_err(|e| format!("{}: {}", FAIL_R_MAX_BRIGHTNESS, e))?;
            Ok((percent * max as f32).round() as u32)
        }
    }
}

fn set_brightness(value: u32, device: &dyn Brightness, interval: Option<Duration>) -> Result<(), Box<dyn std::error::Error>> {
    let max = device.max_brightness()
        .map_err(|e| format!("{}: {}", FAIL_R_MAX_BRIGHTNESS, e))?;
    let actual = device.brightness()
        .map_err(|e| format!("{}: {}", FAIL_R_BRIGHTNESS, e))?;
    let target = std::cmp::min(value, max);

    macro_rules! step_brightness {
        ($range:expr, $interval:expr) => {
            for value in $range {
                device.set_brightness(value)
                    .map_err(|e| format!("{}: {}", FAIL_W_BRIGHTNESS, e))?;
                if value != target {
                    std::thread::sleep($interval);
                }
            }
        };
    }

    use std::cmp::Ordering;
    match (target.cmp(&actual), interval) {
        (Ordering::Greater, Some(interval)) => {
            step_brightness!((actual + 1)..=target, interval);
        }
        (Ordering::Less, Some(interval)) => {
            step_brightness!((target..actual).rev(), interval);
        }
        (Ordering::Greater | Ordering::Less, None) => {
            device.set_brightness(target)
                .map_err(|e| format!("{}: {}", FAIL_W_BRIGHTNESS, e))?;
        }
        (Ordering::Equal, _) => {}
    }

    Ok(())
}
