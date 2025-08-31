use std::num::ParseIntError;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use argh::FromArgs;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum ParseError {
    #[error("invalid percentage value '{value}': must be between 0 and 100")]
    InvalidPercentage { value: String },
    #[error("invalid absolute value '{value}': {source}")]
    InvalidAbsolute {
        value: String,
        source: ParseIntError,
    },
    #[error("invalid duration '{value}': {reason}")]
    InvalidDuration { value: String, reason: String },
    #[error("conflicting flags: cannot use both --increase (-I) and --decrease (-D) together")]
    ConflictingFlags,
    #[error("device path does not exist or is not accessible: {path}")]
    InvalidDevicePath { path: String },
}

/// Small CLI utility for Linux to control brightness on ACPI devices.
#[derive(FromArgs, PartialEq, Debug)]
pub struct SlightCommand {
    /// what to do?
    #[argh(subcommand)]
    pub command: Action,
    /// show detailed error information
    #[argh(switch, short = 'v')]
    pub verbose: bool,
    /// the device to control (path to device directory)
    #[argh(option, short = 'D')]
    pub device: Option<PathBuf>,
}

impl SlightCommand {
    pub fn validate(&self) -> Result<(), ParseError> {
        // Validate device path if provided
        if let Some(device) = &self.device {
            if !device.exists() {
                return Err(ParseError::InvalidDevicePath {
                    path: device.to_string_lossy().to_string(),
                });
            }
        }

        // Validate command-specific constraints
        self.command.validate()
    }
}

#[derive(FromArgs, PartialEq, Debug)]
#[argh(subcommand)]
pub enum Action {
    List(ActionList),
    Get(ActionGet),
    Set(ActionSet),
    Increase(ActionIncrease),
    Decrease(ActionDecrease),
}

impl Action {
    pub fn validate(&self) -> Result<(), ParseError> {
        match self {
            Action::Set(action) => action.validate(),
            Action::Increase(action) => action.validate(),
            Action::Decrease(action) => action.validate(),
            _ => Ok(()),
        }
    }
}

/// list all discovered backlight devices
#[derive(FromArgs, PartialEq, Debug)]
#[argh(subcommand, name = "list")]
pub struct ActionList {
    /// list devices as full paths (not names)
    #[argh(switch, short = 'P')]
    pub paths: bool,
}

/// get the current brightness value
#[derive(FromArgs, PartialEq, Debug)]
#[argh(subcommand, name = "get")]
pub struct ActionGet {
    /// show the value as a percentage
    #[argh(switch, short = 'p')]
    pub percent: bool,
}

/// set the brightness value
#[derive(FromArgs, PartialEq, Debug)]
#[argh(subcommand, name = "set")]
pub struct ActionSet {
    /// percentage (0-100%) or absolute value to set
    #[argh(positional)]
    pub value: Value,
    /// only increase brightness, never decrease
    #[argh(switch, short = 'I')]
    pub increase: bool,
    /// only decrease brightness, never increase
    #[argh(switch, short = 'D')]
    pub decrease: bool,
    /// duration of time when interpolating between 0% and 100% (e.g., 1s, 500ms, 2.5s)
    #[argh(option, short = 't')]
    pub duration: Option<DurationWrapper>,
}

impl ActionSet {
    pub fn validate(&self) -> Result<(), ParseError> {
        if self.increase && self.decrease {
            return Err(ParseError::ConflictingFlags);
        }
        Ok(())
    }
}

/// increase the brightness value
#[derive(FromArgs, PartialEq, Debug)]
#[argh(subcommand, name = "inc")]
pub struct ActionIncrease {
    /// percentage (0-100%) or absolute value to add
    #[argh(positional)]
    pub amount: Value,
    /// duration of time over which to interpolate the change (e.g., 1s, 500ms, 2.5s)
    #[argh(option, short = 't')]
    pub duration: Option<DurationWrapper>,
}

impl ActionIncrease {
    pub fn validate(&self) -> Result<(), ParseError> {
        Ok(())
    }
}

/// decrease the brightness value
#[derive(FromArgs, PartialEq, Debug)]
#[argh(subcommand, name = "dec")]
pub struct ActionDecrease {
    /// percentage (0-100%) or absolute value to subtract
    #[argh(positional)]
    pub amount: Value,
    /// duration of time over which to interpolate the change (e.g., 1s, 500ms, 2.5s)
    #[argh(option, short = 't')]
    pub duration: Option<DurationWrapper>,
}

impl ActionDecrease {
    pub fn validate(&self) -> Result<(), ParseError> {
        Ok(())
    }
}

#[derive(PartialEq, Debug, Copy, Clone)]
pub enum Value {
    Percent(f32),
    Absolute(u32),
}

impl FromStr for Value {
    type Err = ParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let trimmed = value.trim();

        if trimmed.is_empty() {
            return Err(ParseError::InvalidAbsolute {
                value: value.to_string(),
                source: "".parse::<u32>().unwrap_err(),
            });
        }

        if trimmed.ends_with('%') {
            let percent_str = &trimmed[0..trimmed.len() - 1];
            let percent =
                percent_str
                    .parse::<f32>()
                    .map_err(|_| ParseError::InvalidPercentage {
                        value: value.to_string(),
                    })?;

            if !(0.0..=100.0).contains(&percent) {
                return Err(ParseError::InvalidPercentage {
                    value: value.to_string(),
                });
            }

            Ok(Self::Percent(percent / 100.0))
        } else {
            let absolute = trimmed
                .parse::<u32>()
                .map_err(|e| ParseError::InvalidAbsolute {
                    value: value.to_string(),
                    source: e,
                })?;
            Ok(Self::Absolute(absolute))
        }
    }
}

#[derive(PartialEq, Debug, Clone)]
pub struct DurationWrapper(pub Duration);

impl FromStr for DurationWrapper {
    type Err = ParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let trimmed = value.trim();

        if trimmed.is_empty() {
            return Err(ParseError::InvalidDuration {
                value: value.to_string(),
                reason: "empty duration".to_string(),
            });
        }

        let duration = parse_duration(trimmed).map_err(|reason| ParseError::InvalidDuration {
            value: value.to_string(),
            reason,
        })?;

        if duration.is_zero() {
            return Err(ParseError::InvalidDuration {
                value: value.to_string(),
                reason: "duration must be greater than zero".to_string(),
            });
        }

        Ok(DurationWrapper(duration))
    }
}

fn parse_duration(value: &str) -> Result<Duration, String> {
    macro_rules! parse_with_suffix {
        ($suffix:expr, $suffix_len:expr, $constructor:expr) => {
            if value.ends_with($suffix) {
                let num_part = &value[0..value.len() - $suffix_len];
                let num: f64 = num_part.parse().map_err(|_| {
                    format!("invalid number '{}' before suffix '{}'", num_part, $suffix)
                })?;

                if num < 0.0 {
                    return Err("duration cannot be negative".to_string());
                }

                return Ok($constructor(num));
            }
        };
    }

    fn from_minutes(minutes: f64) -> Duration {
        Duration::from_secs_f64(minutes * 60.0)
    }

    fn from_deciseconds(ds: f64) -> Duration {
        Duration::from_secs_f64(ds / 10.0)
    }

    parse_with_suffix!("ms", 2, |x: f64| Duration::from_secs_f64(x / 1000.0));
    parse_with_suffix!("ds", 2, from_deciseconds);
    parse_with_suffix!("s", 1, Duration::from_secs_f64);
    parse_with_suffix!("m", 1, from_minutes);

    // Try parsing as plain seconds if no suffix
    let num: f64 = value.parse().map_err(|_| {
        "invalid duration format. Expected formats: '1s', '500ms', '2.5s', '1m', '10ds'".to_string()
    })?;

    if num < 0.0 {
        return Err("duration cannot be negative".to_string());
    }

    Ok(Duration::from_secs_f64(num))
}

#[cfg(test)]
mod tests;
