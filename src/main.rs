mod cli;
mod device;
mod discovery;

use std::{any::Any, path::Path, process, sync::OnceLock, time::Duration};

use serde::Serialize;
use serde_json;

use crate::{
  cli::{ActionList, SlightCommand, Value},
  device::{
    Backlight,
    BacklightDevice,
    Brightness,
    DeviceType,
    LedDevice,
    PowerState,
  },
  discovery::{Capability, DeviceDetail},
};

const FAIL_FIND_DEFAULT_DEVICE: &str = "failed to find a default device";
const CURRENT_BRIGHTNESS_GREATER: &str =
  "current brightness is greater than target, doing nothing";
const CURRENT_BRIGHTNESS_LESS: &str =
  "current brightness is less than target, doing nothing";

const DEFAULT_DEVICE_PATHS: &[&str; 2] =
  &["/sys/class/backlight", "/sys/class/leds"];

#[derive(Serialize)]
struct DeviceInfo {
  name:              String,
  path:              String,
  brightness:        u32,
  max_brightness:    u32,
  #[serde(skip_serializing_if = "Option::is_none")]
  percent:           Option<u32>,
  #[serde(skip_serializing_if = "Option::is_none")]
  bl_power:          Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  actual_brightness: Option<u32>,
  #[serde(skip_serializing_if = "Option::is_none")]
  device_type:       Option<String>,
}

fn main() {
  let result = run();

  match result {
    Ok(()) => {},
    Err(e) => {
      eprintln!("Error: {}", e);
      process::exit(1);
    },
  }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
  let args: SlightCommand = argh::from_env();

  // Validate arguments early
  if let Err(e) = args.validate() {
    return Err(Box::new(e));
  }

  static FOUND_DEVICES: OnceLock<Vec<DeviceDetail>> = OnceLock::new();
  let found_devices = FOUND_DEVICES.get_or_init(find_devices);

  fn default_device(
    found: &[DeviceDetail],
  ) -> Result<DeviceDetail, Box<dyn std::error::Error>> {
    found
      .first()
      .cloned()
      .ok_or_else(|| FAIL_FIND_DEFAULT_DEVICE.into())
  }

  let verbose = args.verbose;

  use cli::{Action::*, ActionDecrease, ActionGet, ActionIncrease, ActionSet};

  match args.command {
    List(ActionList { paths, json }) => {
      if json {
        let devices: Vec<_> = found_devices
          .iter()
          .map(|d| {
            serde_json::json!({
              "name": d.name,
              "path": d.path.display().to_string(),
            })
          })
          .collect();
        println!("{}", serde_json::to_string(&devices).unwrap());
      } else {
        for device in found_devices.iter() {
          if paths {
            println!("{}", device.path.display());
          } else {
            println!("{}", device.name);
          }
        }
      }
    },
    Get(ActionGet { percent, json }) => {
      let device_path = match args.device {
        Some(path) => path,
        None => default_device(&found_devices)?.path,
      };

      let device = create_device(&device_path, &found_devices)?;
      let actual = device.brightness()?;
      let max = device.max_brightness()?;

      if json {
        let mut info = DeviceInfo {
          name:              device.device_name().to_string(),
          path:              device.device_path().to_string_lossy().to_string(),
          brightness:        actual,
          max_brightness:    max,
          percent:           if percent {
            Some(((actual as f32 / max as f32) * 100.0).round() as u32)
          } else {
            None
          },
          bl_power:          None,
          actual_brightness: None,
          device_type:       None,
        };

        // If it's a BacklightDevice, add more fields
        if let Some(backlight_device) =
          device.as_ref().as_any().downcast_ref::<BacklightDevice>()
        {
          info.bl_power = Some(format!(
            "{}",
            backlight_device.bl_power().unwrap_or(PowerState::Unblank)
          ));
          info.actual_brightness =
            Some(backlight_device.actual_brightness().unwrap_or(actual));
          info.device_type = Some(format!(
            "{}",
            backlight_device
              .device_type()
              .unwrap_or(DeviceType::Platform)
          ));
        }

        println!("{}", serde_json::to_string(&info).unwrap());
      } else {
        if percent {
          let percent_val =
            ((actual as f32 / max as f32) * 100.0).round() as u32;
          println!("{}%", percent_val);
        } else {
          println!("{}", actual);
        }
      }
    },
    Set(ActionSet {
      value,
      increase,
      decrease,
      duration,
      json,
    }) => {
      let device_path = match args.device {
        Some(path) => path,
        None => default_device(&found_devices)?.path,
      };

      let device = create_device(&device_path, &found_devices)?;
      let current = device.brightness()?;
      let value = value_to_absolute(value, &*device)?;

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
        let max = device.max_brightness()?;
        let duration = duration.map(|d| d.0 / max);
        set_brightness(value, &*device, duration)?;
      }

      // Output JSON if requested
      if json {
        let final_brightness = device.brightness()?;
        let max = device.max_brightness()?;
        let mut info = DeviceInfo {
          name:              device.device_name().to_string(),
          path:              device.device_path().to_string_lossy().to_string(),
          brightness:        final_brightness,
          max_brightness:    max,
          percent:           Some(
            ((final_brightness as f32 / max as f32) * 100.0).round() as u32,
          ),
          bl_power:          None,
          actual_brightness: None,
          device_type:       None,
        };

        if let Some(backlight_device) =
          device.as_ref().as_any().downcast_ref::<BacklightDevice>()
        {
          info.bl_power = Some(format!(
            "{}",
            backlight_device.bl_power().unwrap_or(PowerState::Unblank)
          ));
          info.actual_brightness = Some(
            backlight_device
              .actual_brightness()
              .unwrap_or(final_brightness),
          );
          info.device_type = Some(format!(
            "{}",
            backlight_device
              .device_type()
              .unwrap_or(DeviceType::Platform)
          ));
        }

        println!("{}", serde_json::to_string(&info).unwrap());
      }
    },
    Increase(ActionIncrease {
      amount,
      duration,
      json,
    }) => {
      let device_path = match args.device {
        Some(path) => path,
        None => default_device(&found_devices)?.path,
      };

      let device = create_device(&device_path, &found_devices)?;
      let delta = value_to_absolute(amount, &*device)?;
      let current = device.brightness()?;
      let value = current.saturating_add(delta);
      let duration = duration.map(|d| d.0 / delta);
      set_brightness(value, &*device, duration)?;

      // Output JSON if requested
      if json {
        let final_brightness = device.brightness()?;
        let max = device.max_brightness()?;
        let mut info = DeviceInfo {
          name:              device.device_name().to_string(),
          path:              device.device_path().to_string_lossy().to_string(),
          brightness:        final_brightness,
          max_brightness:    max,
          percent:           Some(
            ((final_brightness as f32 / max as f32) * 100.0).round() as u32,
          ),
          bl_power:          None,
          actual_brightness: None,
          device_type:       None,
        };

        if let Some(backlight_device) =
          device.as_ref().as_any().downcast_ref::<BacklightDevice>()
        {
          info.bl_power = Some(format!(
            "{}",
            backlight_device.bl_power().unwrap_or(PowerState::Unblank)
          ));
          info.actual_brightness = Some(
            backlight_device
              .actual_brightness()
              .unwrap_or(final_brightness),
          );
          info.device_type = Some(format!(
            "{}",
            backlight_device
              .device_type()
              .unwrap_or(DeviceType::Platform)
          ));
        }

        println!("{}", serde_json::to_string(&info).unwrap());
      }
    },
    Decrease(ActionDecrease {
      amount,
      duration,
      json,
    }) => {
      let device_path = match args.device {
        Some(path) => path,
        None => default_device(&found_devices)?.path,
      };

      let device = create_device(&device_path, &found_devices)?;
      let delta = value_to_absolute(amount, &*device)?;
      let current = device.brightness()?;
      let value = current.saturating_sub(delta);
      let duration = duration.map(|d| d.0 / delta);
      set_brightness(value, &*device, duration)?;

      // Output JSON if requested
      if json {
        let final_brightness = device.brightness()?;
        let max = device.max_brightness()?;
        let mut info = DeviceInfo {
          name:              device.device_name().to_string(),
          path:              device.device_path().to_string_lossy().to_string(),
          brightness:        final_brightness,
          max_brightness:    max,
          percent:           Some(
            ((final_brightness as f32 / max as f32) * 100.0).round() as u32,
          ),
          bl_power:          None,
          actual_brightness: None,
          device_type:       None,
        };

        if let Some(backlight_device) =
          device.as_ref().as_any().downcast_ref::<BacklightDevice>()
        {
          info.bl_power = Some(format!(
            "{}",
            backlight_device.bl_power().unwrap_or(PowerState::Unblank)
          ));
          info.actual_brightness = Some(
            backlight_device
              .actual_brightness()
              .unwrap_or(final_brightness),
          );
          info.device_type = Some(format!(
            "{}",
            backlight_device
              .device_type()
              .unwrap_or(DeviceType::Platform)
          ));
        }

        println!("{}", serde_json::to_string(&info).unwrap());
      }
    },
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

fn create_device(
  device_path: &Path,
  found_devices: &[DeviceDetail],
) -> Result<Box<dyn Brightness>, Box<dyn std::error::Error>> {
  // Find the device detail to determine its capability
  let device_detail = found_devices
    .iter()
    .find(|d| d.path == device_path)
    .ok_or_else(|| {
      // If not in found devices, try to determine capability from path
      if device_path.to_string_lossy().contains("backlight") {
        Capability::Backlight
      } else {
        Capability::Brightness
      }
    });

  let capability = device_detail.map(|d| d.capability).unwrap_or_else(|c| c);

  match capability {
    Capability::Backlight => {
      let device = BacklightDevice::new(device_path.to_path_buf())?;
      Ok(Box::new(device))
    },
    Capability::Brightness => {
      let device = LedDevice::new(device_path.to_path_buf())?;
      Ok(Box::new(device))
    },
    Capability::None => {
      Err(
        format!(
          "Device at {} does not support brightness control",
          device_path.display()
        )
        .into(),
      )
    },
  }
}

fn value_to_absolute(
  value: Value,
  device: &dyn Brightness,
) -> Result<u32, Box<dyn std::error::Error>> {
  match value {
    Value::Absolute(value) => Ok(value),
    Value::Percent(percent) => {
      let max = device.max_brightness()?;
      Ok((percent * max as f32).round() as u32)
    },
  }
}

fn set_brightness(
  value: u32,
  device: &dyn Brightness,
  interval: Option<Duration>,
) -> Result<(), Box<dyn std::error::Error>> {
  let max = device.max_brightness()?;
  let actual = device.brightness()?;
  let target = std::cmp::min(value, max);

  macro_rules! step_brightness {
    ($range:expr, $interval:expr) => {
      for value in $range {
        device.set_brightness(value)?;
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
    },
    (Ordering::Less, Some(interval)) => {
      step_brightness!((target..actual).rev(), interval);
    },
    (Ordering::Greater | Ordering::Less, None) => {
      device.set_brightness(target)?;
    },
    (Ordering::Equal, _) => {},
  }

  Ok(())
}
