use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};

use once_cell::unsync::OnceCell;
use strum::EnumString;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum DeviceError {
    #[error("device not found: {path}")]
    NotFound { path: String },

    #[error("permission denied accessing device: {path}")]
    PermissionDenied { path: String },

    #[error("device path is not a directory: {path}")]
    NotADirectory { path: String },

    #[error("required device file not found: {file} in {device}")]
    MissingDeviceFile { device: String, file: String },

    #[error("failed to parse {file} in device {device}: {reason}")]
    ParseError {
        device: String,
        file: String,
        reason: String,
    },

    #[error("invalid brightness value {value}: must be between 0 and {max}")]
    InvalidBrightness { value: u32, max: u32 },

    #[error("device is read-only: {device}")]
    ReadOnly { device: String },

    #[error("device file is corrupted or has unexpected format: {file} in {device}")]
    CorruptedFile { device: String, file: String },

    #[error("device operation timed out: {operation} on {device}")]
    Timeout { device: String, operation: String },

    #[error("IO error in device {device}: {source}")]
    Io {
        device: String,
        #[source]
        source: std::io::Error,
    },

    #[error("unsupported device type: {device_type} for device {device}")]
    UnsupportedDeviceType { device: String, device_type: String },
}

impl DeviceError {
    pub fn not_found(path: &Path) -> Self {
        Self::NotFound {
            path: path.to_string_lossy().to_string(),
        }
    }

    pub fn permission_denied(path: &Path) -> Self {
        Self::PermissionDenied {
            path: path.to_string_lossy().to_string(),
        }
    }

    pub fn not_a_directory(path: &Path) -> Self {
        Self::NotADirectory {
            path: path.to_string_lossy().to_string(),
        }
    }

    pub fn missing_device_file(device: &Path, file: &str) -> Self {
        Self::MissingDeviceFile {
            device: device.to_string_lossy().to_string(),
            file: file.to_string(),
        }
    }

    pub fn parse_error(device: &Path, file: &str, reason: &str) -> Self {
        Self::ParseError {
            device: device.to_string_lossy().to_string(),
            file: file.to_string(),
            reason: reason.to_string(),
        }
    }

    pub fn invalid_brightness(value: u32, max: u32) -> Self {
        Self::InvalidBrightness { value, max }
    }

    pub fn read_only(device: &Path) -> Self {
        Self::ReadOnly {
            device: device.to_string_lossy().to_string(),
        }
    }

    pub fn corrupted_file(device: &Path, file: &str) -> Self {
        Self::CorruptedFile {
            device: device.to_string_lossy().to_string(),
            file: file.to_string(),
        }
    }

    pub fn timeout(device: &Path, operation: &str) -> Self {
        Self::Timeout {
            device: device.to_string_lossy().to_string(),
            operation: operation.to_string(),
        }
    }

    pub fn io_error(device: &Path, source: std::io::Error) -> Self {
        Self::Io {
            device: device.to_string_lossy().to_string(),
            source,
        }
    }

    pub fn unsupported_device_type(device: &Path, device_type: &str) -> Self {
        Self::UnsupportedDeviceType {
            device: device.to_string_lossy().to_string(),
            device_type: device_type.to_string(),
        }
    }
}

pub type DeviceResult<T> = Result<T, DeviceError>;

#[derive(PartialEq, Debug, Clone, Copy)]
pub enum PowerState {
    Unblank = 0,
    Powerdown = 4,
}

impl fmt::Display for PowerState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", *self as u8)
    }
}

impl TryFrom<u8> for PowerState {
    type Error = DeviceError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(PowerState::Unblank),
            4 => Ok(PowerState::Powerdown),
            _ => Err(DeviceError::ParseError {
                device: "unknown".to_string(),
                file: "bl_power".to_string(),
                reason: format!("invalid power state value: {}", value),
            }),
        }
    }
}

#[derive(EnumString, PartialEq, Debug, Clone, Copy)]
#[strum(serialize_all = "lowercase")]
pub enum DeviceType {
    Firmware,
    Platform,
    Raw,
}

impl fmt::Display for DeviceType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}",
            match self {
                DeviceType::Firmware => "firmware",
                DeviceType::Platform => "platform",
                DeviceType::Raw => "raw",
            }
        )
    }
}

/// This API corresponds to the basics that `sysfs-class-led` and
/// `sysfs-class-backlight` have in common.
pub trait Brightness {
    fn brightness(&self) -> DeviceResult<u32>;
    fn set_brightness(&self, value: u32) -> DeviceResult<()>;
    fn max_brightness(&self) -> DeviceResult<u32>;
    fn device_name(&self) -> &str;
    fn device_path(&self) -> &Path;
}

/// This API corresponds to:
/// <https://www.kernel.org/doc/Documentation/ABI/stable/sysfs-class-backlight>
pub trait Backlight: Brightness {
    fn bl_power(&self) -> DeviceResult<PowerState>;
    fn set_bl_power(&self, value: PowerState) -> DeviceResult<()>;
    fn actual_brightness(&self) -> DeviceResult<u32>;
    fn device_type(&self) -> DeviceResult<DeviceType>;
}

#[derive(Debug)]
pub struct LedDevice {
    name: String,
    path: PathBuf,
    file_brightness: OnceCell<File>,
    max_brightness: OnceCell<u32>,
}

#[derive(Debug)]
pub struct BacklightDevice {
    name: String,
    path: PathBuf,
    file_bl_power: OnceCell<File>,
    file_brightness: OnceCell<File>,
    file_actual_brightness: OnceCell<File>,
    max_brightness: OnceCell<u32>,
    device_type: OnceCell<DeviceType>,
}

impl LedDevice {
    pub fn new(path: PathBuf) -> DeviceResult<Self> {
        // Validate the device path exists and is a directory
        if !path.exists() {
            return Err(DeviceError::not_found(&path));
        }

        if !path.is_dir() {
            return Err(DeviceError::not_a_directory(&path));
        }

        // Validate required files exist
        let brightness_file = path.join("brightness");
        let max_brightness_file = path.join("max_brightness");

        if !brightness_file.exists() {
            return Err(DeviceError::missing_device_file(&path, "brightness"));
        }

        if !max_brightness_file.exists() {
            return Err(DeviceError::missing_device_file(&path, "max_brightness"));
        }

        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| DeviceError::parse_error(&path, "device_name", "invalid device path"))?
            .to_string();

        Ok(Self {
            name,
            path,
            file_brightness: OnceCell::new(),
            max_brightness: OnceCell::new(),
        })
    }
}

impl BacklightDevice {
    pub fn new(path: PathBuf) -> DeviceResult<Self> {
        // Validate the device path exists and is a directory
        if !path.exists() {
            return Err(DeviceError::not_found(&path));
        }

        if !path.is_dir() {
            return Err(DeviceError::not_a_directory(&path));
        }

        // Validate required files exist
        let required_files = [
            "brightness",
            "max_brightness",
            "bl_power",
            "actual_brightness",
            "type",
        ];
        for file in &required_files {
            if !path.join(file).exists() {
                return Err(DeviceError::missing_device_file(&path, file));
            }
        }

        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| DeviceError::parse_error(&path, "device_name", "invalid device path"))?
            .to_string();

        Ok(Self {
            name,
            path,
            file_bl_power: OnceCell::new(),
            file_brightness: OnceCell::new(),
            file_actual_brightness: OnceCell::new(),
            max_brightness: OnceCell::new(),
            device_type: OnceCell::new(),
        })
    }
}

macro_rules! device_file {
    ($self:ident, $field:ident, $subpath:literal, $write:literal) => {
        $self.$field.get_or_try_init(|| {
            let file_path = $self.path.join($subpath);
            OpenOptions::new()
                .read(true)
                .write($write)
                .open(&file_path)
                .map_err(|e| match e.kind() {
                    std::io::ErrorKind::NotFound => {
                        DeviceError::missing_device_file(&$self.path, $subpath)
                    }
                    std::io::ErrorKind::PermissionDenied => {
                        DeviceError::permission_denied(&file_path)
                    }
                    _ => DeviceError::io_error(&$self.path, e),
                })
        })
    };
}

fn read_device_file_u32(path: &Path, file_path: &Path, content_name: &str) -> DeviceResult<u32> {
    let mut file = File::open(file_path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => DeviceError::missing_device_file(path, content_name),
        std::io::ErrorKind::PermissionDenied => DeviceError::permission_denied(file_path),
        _ => DeviceError::io_error(path, e),
    })?;

    let mut buf = String::new();
    file.read_to_string(&mut buf)
        .map_err(|e| DeviceError::io_error(path, e))?;

    let trimmed = buf.trim();
    if trimmed.is_empty() {
        return Err(DeviceError::corrupted_file(path, content_name));
    }

    trimmed.parse().map_err(|_| {
        DeviceError::parse_error(
            path,
            content_name,
            &format!("invalid number: '{}'", trimmed),
        )
    })
}

fn read_device_file_string(
    path: &Path,
    file_path: &Path,
    content_name: &str,
) -> DeviceResult<String> {
    let mut file = File::open(file_path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => DeviceError::missing_device_file(path, content_name),
        std::io::ErrorKind::PermissionDenied => DeviceError::permission_denied(file_path),
        _ => DeviceError::io_error(path, e),
    })?;

    let mut buf = String::new();
    file.read_to_string(&mut buf)
        .map_err(|e| DeviceError::io_error(path, e))?;

    let trimmed = buf.trim();
    if trimmed.is_empty() {
        return Err(DeviceError::corrupted_file(path, content_name));
    }

    Ok(trimmed.to_string())
}

impl Brightness for LedDevice {
    fn brightness(&self) -> DeviceResult<u32> {
        let mut file = device_file!(self, file_brightness, "brightness", true)?;
        let mut buf = String::new();

        file.read_to_string(&mut buf)
            .map_err(|e| DeviceError::io_error(&self.path, e))?;

        file.rewind()
            .map_err(|e| DeviceError::io_error(&self.path, e))?;

        let trimmed = buf.trim();
        if trimmed.is_empty() {
            return Err(DeviceError::corrupted_file(&self.path, "brightness"));
        }

        trimmed.parse().map_err(|_| {
            DeviceError::parse_error(
                &self.path,
                "brightness",
                &format!("invalid number: '{}'", trimmed),
            )
        })
    }

    fn set_brightness(&self, value: u32) -> DeviceResult<()> {
        let max = self.max_brightness()?;
        if value > max {
            return Err(DeviceError::invalid_brightness(value, max));
        }

        let mut file = device_file!(self, file_brightness, "brightness", true)?;

        write!(file, "{}", value).map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => DeviceError::read_only(&self.path),
            _ => DeviceError::io_error(&self.path, e),
        })?;

        file.rewind()
            .map_err(|e| DeviceError::io_error(&self.path, e))?;

        file.flush()
            .map_err(|e| DeviceError::io_error(&self.path, e))
    }

    fn max_brightness(&self) -> DeviceResult<u32> {
        self.max_brightness
            .get_or_try_init(|| {
                read_device_file_u32(
                    &self.path,
                    &self.path.join("max_brightness"),
                    "max_brightness",
                )
            })
            .copied()
    }

    fn device_name(&self) -> &str {
        &self.name
    }

    fn device_path(&self) -> &Path {
        &self.path
    }
}

impl Brightness for BacklightDevice {
    fn brightness(&self) -> DeviceResult<u32> {
        let mut file = device_file!(self, file_brightness, "brightness", true)?;
        let mut buf = String::new();

        file.read_to_string(&mut buf)
            .map_err(|e| DeviceError::io_error(&self.path, e))?;

        file.rewind()
            .map_err(|e| DeviceError::io_error(&self.path, e))?;

        let trimmed = buf.trim();
        if trimmed.is_empty() {
            return Err(DeviceError::corrupted_file(&self.path, "brightness"));
        }

        trimmed.parse().map_err(|_| {
            DeviceError::parse_error(
                &self.path,
                "brightness",
                &format!("invalid number: '{}'", trimmed),
            )
        })
    }

    fn set_brightness(&self, value: u32) -> DeviceResult<()> {
        let max = self.max_brightness()?;
        if value > max {
            return Err(DeviceError::invalid_brightness(value, max));
        }

        let mut file = device_file!(self, file_brightness, "brightness", true)?;

        write!(file, "{}", value).map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => DeviceError::read_only(&self.path),
            _ => DeviceError::io_error(&self.path, e),
        })?;

        file.rewind()
            .map_err(|e| DeviceError::io_error(&self.path, e))?;

        file.flush()
            .map_err(|e| DeviceError::io_error(&self.path, e))
    }

    fn max_brightness(&self) -> DeviceResult<u32> {
        self.max_brightness
            .get_or_try_init(|| {
                read_device_file_u32(
                    &self.path,
                    &self.path.join("max_brightness"),
                    "max_brightness",
                )
            })
            .copied()
    }

    fn device_name(&self) -> &str {
        &self.name
    }

    fn device_path(&self) -> &Path {
        &self.path
    }
}

impl Backlight for BacklightDevice {
    fn bl_power(&self) -> DeviceResult<PowerState> {
        let mut file = device_file!(self, file_bl_power, "bl_power", true)?;
        let mut buf = [0u8; 1];

        file.read_exact(&mut buf)
            .map_err(|e| DeviceError::io_error(&self.path, e))?;

        file.rewind()
            .map_err(|e| DeviceError::io_error(&self.path, e))?;

        let value = match buf[0] {
            b'0' => 0,
            b'4' => 4,
            other => {
                return Err(DeviceError::parse_error(
                    &self.path,
                    "bl_power",
                    &format!("invalid power state: {}", other as char),
                ));
            }
        };

        PowerState::try_from(value).map_err(|mut e| {
            if let DeviceError::ParseError { device, .. } = &mut e {
                *device = self.path.to_string_lossy().to_string();
            }
            e
        })
    }

    fn set_bl_power(&self, value: PowerState) -> DeviceResult<()> {
        let mut file = device_file!(self, file_bl_power, "bl_power", true)?;

        write!(file, "{}", value).map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => DeviceError::read_only(&self.path),
            _ => DeviceError::io_error(&self.path, e),
        })?;

        file.rewind()
            .map_err(|e| DeviceError::io_error(&self.path, e))?;

        file.flush()
            .map_err(|e| DeviceError::io_error(&self.path, e))
    }

    fn actual_brightness(&self) -> DeviceResult<u32> {
        let mut file = device_file!(self, file_actual_brightness, "actual_brightness", false)?;
        let mut buf = String::new();

        file.read_to_string(&mut buf)
            .map_err(|e| DeviceError::io_error(&self.path, e))?;

        file.rewind()
            .map_err(|e| DeviceError::io_error(&self.path, e))?;

        let trimmed = buf.trim();
        if trimmed.is_empty() {
            return Err(DeviceError::corrupted_file(&self.path, "actual_brightness"));
        }

        trimmed.parse().map_err(|_| {
            DeviceError::parse_error(
                &self.path,
                "actual_brightness",
                &format!("invalid number: '{}'", trimmed),
            )
        })
    }

    fn device_type(&self) -> DeviceResult<DeviceType> {
        self.device_type
            .get_or_try_init(|| {
                let type_str =
                    read_device_file_string(&self.path, &self.path.join("type"), "type")?;
                type_str
                    .parse()
                    .map_err(|_| DeviceError::unsupported_device_type(&self.path, &type_str))
            })
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::*;

    fn create_test_led_device(
        brightness: u32,
        max_brightness: u32,
    ) -> (tempfile::TempDir, PathBuf) {
        let temp_dir = tempdir().unwrap();
        let device_path = temp_dir.path().join("test_led");
        fs::create_dir(&device_path).unwrap();

        fs::write(device_path.join("brightness"), brightness.to_string()).unwrap();
        fs::write(
            device_path.join("max_brightness"),
            max_brightness.to_string(),
        )
        .unwrap();

        (temp_dir, device_path)
    }

    fn create_test_backlight_device(
        brightness: u32,
        max_brightness: u32,
    ) -> (tempfile::TempDir, PathBuf) {
        let temp_dir = tempdir().unwrap();
        let device_path = temp_dir.path().join("test_backlight");
        fs::create_dir(&device_path).unwrap();

        fs::write(device_path.join("brightness"), brightness.to_string()).unwrap();
        fs::write(
            device_path.join("max_brightness"),
            max_brightness.to_string(),
        )
        .unwrap();
        fs::write(device_path.join("bl_power"), "0").unwrap();
        fs::write(
            device_path.join("actual_brightness"),
            brightness.to_string(),
        )
        .unwrap();
        fs::write(device_path.join("type"), "platform").unwrap();

        (temp_dir, device_path)
    }

    #[test]
    fn test_led_device_creation_success() {
        let (_temp, device_path) = create_test_led_device(50, 100);
        let device = LedDevice::new(device_path);
        assert!(device.is_ok());
    }

    #[test]
    fn test_led_device_creation_missing_directory() {
        let device = LedDevice::new(PathBuf::from("/nonexistent/path"));
        assert!(matches!(device, Err(DeviceError::NotFound { .. })));
    }

    #[test]
    fn test_led_device_creation_missing_brightness_file() {
        let temp_dir = tempdir().unwrap();
        let device_path = temp_dir.path().join("test_led");
        fs::create_dir(&device_path).unwrap();
        fs::write(device_path.join("max_brightness"), "100").unwrap();

        let device = LedDevice::new(device_path);
        assert!(matches!(device, Err(DeviceError::MissingDeviceFile { .. })));
    }

    #[test]
    fn test_led_device_brightness_operations() {
        let (_temp, device_path) = create_test_led_device(50, 100);
        let device = LedDevice::new(device_path).unwrap();

        assert_eq!(device.brightness().unwrap(), 50);
        assert_eq!(device.max_brightness().unwrap(), 100);

        device.set_brightness(75).unwrap();
        assert_eq!(device.brightness().unwrap(), 75);
    }

    #[test]
    fn test_led_device_invalid_brightness() {
        let (_temp, device_path) = create_test_led_device(50, 100);
        let device = LedDevice::new(device_path).unwrap();

        let result = device.set_brightness(150);
        assert!(matches!(
            result,
            Err(DeviceError::InvalidBrightness {
                value: 150,
                max: 100
            })
        ));
    }

    #[test]
    fn test_backlight_device_creation_success() {
        let (_temp, device_path) = create_test_backlight_device(50, 100);
        let device = BacklightDevice::new(device_path);
        assert!(device.is_ok());
    }

    #[test]
    fn test_backlight_device_operations() {
        let (_temp, device_path) = create_test_backlight_device(50, 100);
        let device = BacklightDevice::new(device_path).unwrap();

        assert_eq!(device.brightness().unwrap(), 50);
        assert_eq!(device.max_brightness().unwrap(), 100);
        assert_eq!(device.actual_brightness().unwrap(), 50);
        assert_eq!(device.bl_power().unwrap(), PowerState::Unblank);
        assert_eq!(device.device_type().unwrap(), DeviceType::Platform);
    }

    #[test]
    fn test_power_state_conversion() {
        assert_eq!(PowerState::try_from(0).unwrap(), PowerState::Unblank);
        assert_eq!(PowerState::try_from(4).unwrap(), PowerState::Powerdown);
        assert!(PowerState::try_from(2).is_err());
    }

    #[test]
    fn test_device_error_display() {
        let err = DeviceError::invalid_brightness(150, 100);
        assert!(err.to_string().contains("150"));
        assert!(err.to_string().contains("100"));

        let err = DeviceError::not_found(Path::new("/test/path"));
        assert!(err.to_string().contains("/test/path"));
    }
}
