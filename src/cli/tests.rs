use std::path::PathBuf;
use std::time::Duration;

use super::*;

#[test]
fn test_value_parsing_valid_percentages() {
    assert_eq!("0%".parse::<Value>().unwrap(), Value::Percent(0.0));
    assert_eq!("50%".parse::<Value>().unwrap(), Value::Percent(0.5));
    assert_eq!("100%".parse::<Value>().unwrap(), Value::Percent(1.0));
    assert_eq!("25.5%".parse::<Value>().unwrap(), Value::Percent(0.255));
    assert_eq!("99.9%".parse::<Value>().unwrap(), Value::Percent(0.999));
}

#[test]
fn test_value_parsing_valid_absolutes() {
    assert_eq!("0".parse::<Value>().unwrap(), Value::Absolute(0));
    assert_eq!("100".parse::<Value>().unwrap(), Value::Absolute(100));
    assert_eq!("255".parse::<Value>().unwrap(), Value::Absolute(255));
    assert_eq!("1000".parse::<Value>().unwrap(), Value::Absolute(1000));
}

#[test]
fn test_value_parsing_invalid_percentages() {
    assert!("101%".parse::<Value>().is_err());
    assert!("-1%".parse::<Value>().is_err());
    assert!("-50%".parse::<Value>().is_err());
    assert!("150%".parse::<Value>().is_err());
    assert!("abc%".parse::<Value>().is_err());
    assert!("1.2.3%".parse::<Value>().is_err());
    assert!("%".parse::<Value>().is_err());
}

#[test]
fn test_value_parsing_invalid_absolutes() {
    assert!("abc".parse::<Value>().is_err());
    assert!("-5".parse::<Value>().is_err());
    assert!("-100".parse::<Value>().is_err());
    assert!("".parse::<Value>().is_err());
    assert!("1.5".parse::<Value>().is_err()); // f32 not allowed for absolute
    assert!("1a".parse::<Value>().is_err());
    assert!("a1".parse::<Value>().is_err());
}

#[test]
fn test_value_parsing_whitespace() {
    assert_eq!(" 50% ".parse::<Value>().unwrap(), Value::Percent(0.5));
    assert_eq!(" 100 ".parse::<Value>().unwrap(), Value::Absolute(100));
    assert_eq!("\t50%\n".parse::<Value>().unwrap(), Value::Percent(0.5));
}

#[test]
fn test_duration_parsing_valid() {
    assert_eq!(
        "1s".parse::<DurationWrapper>().unwrap().0,
        Duration::from_secs(1)
    );
    assert_eq!(
        "500ms".parse::<DurationWrapper>().unwrap().0,
        Duration::from_millis(500)
    );
    assert_eq!(
        "1000ms".parse::<DurationWrapper>().unwrap().0,
        Duration::from_secs(1)
    );
    assert_eq!(
        "2.5s".parse::<DurationWrapper>().unwrap().0,
        Duration::from_secs_f64(2.5)
    );
    assert_eq!(
        "1m".parse::<DurationWrapper>().unwrap().0,
        Duration::from_secs(60)
    );
    assert_eq!(
        "2m".parse::<DurationWrapper>().unwrap().0,
        Duration::from_secs(120)
    );
    assert_eq!(
        "10ds".parse::<DurationWrapper>().unwrap().0,
        Duration::from_secs(1)
    );
    assert_eq!(
        "5".parse::<DurationWrapper>().unwrap().0,
        Duration::from_secs(5)
    );
    assert_eq!(
        "0.1s".parse::<DurationWrapper>().unwrap().0,
        Duration::from_millis(100)
    );
    assert_eq!(
        "0.5".parse::<DurationWrapper>().unwrap().0,
        Duration::from_millis(500)
    );
}

#[test]
fn test_duration_parsing_invalid() {
    assert!("0s".parse::<DurationWrapper>().is_err());
    assert!("0ms".parse::<DurationWrapper>().is_err());
    assert!("0".parse::<DurationWrapper>().is_err());
    assert!("-1s".parse::<DurationWrapper>().is_err());
    assert!("-500ms".parse::<DurationWrapper>().is_err());
    assert!("abc".parse::<DurationWrapper>().is_err());
    assert!("".parse::<DurationWrapper>().is_err());
    assert!("1x".parse::<DurationWrapper>().is_err());
    assert!("1hour".parse::<DurationWrapper>().is_err());
    assert!("s".parse::<DurationWrapper>().is_err());
    assert!("ms".parse::<DurationWrapper>().is_err());
    assert!("1.2.3s".parse::<DurationWrapper>().is_err());
}

#[test]
fn test_duration_parsing_whitespace() {
    assert_eq!(
        " 1s ".parse::<DurationWrapper>().unwrap().0,
        Duration::from_secs(1)
    );
    assert_eq!(
        "\t500ms\n".parse::<DurationWrapper>().unwrap().0,
        Duration::from_millis(500)
    );
}

#[test]
fn test_action_set_validate_conflicting_flags() {
    let action = ActionSet {
        value: Value::Percent(0.5),
        increase: true,
        decrease: true,
        duration: None,
    };
    assert!(matches!(
        action.validate(),
        Err(ParseError::ConflictingFlags)
    ));
}

#[test]
fn test_action_set_validate_no_conflict() {
    let action_increase = ActionSet {
        value: Value::Percent(0.5),
        increase: true,
        decrease: false,
        duration: None,
    };
    assert!(action_increase.validate().is_ok());

    let action_decrease = ActionSet {
        value: Value::Percent(0.5),
        increase: false,
        decrease: true,
        duration: None,
    };
    assert!(action_decrease.validate().is_ok());

    let action_neither = ActionSet {
        value: Value::Percent(0.5),
        increase: false,
        decrease: false,
        duration: None,
    };
    assert!(action_neither.validate().is_ok());
}

#[test]
fn test_action_increase_validate() {
    let action = ActionIncrease {
        amount: Value::Percent(0.1),
        duration: None,
    };
    assert!(action.validate().is_ok());
}

#[test]
fn test_action_decrease_validate() {
    let action = ActionDecrease {
        amount: Value::Percent(0.1),
        duration: None,
    };
    assert!(action.validate().is_ok());
}

#[test]
fn test_parse_error_display() {
    let err = ParseError::InvalidPercentage {
        value: "150%".to_string(),
    };
    assert!(err.to_string().contains("150%"));
    assert!(err.to_string().contains("must be between 0 and 100"));

    let err = ParseError::ConflictingFlags;
    assert!(err.to_string().contains("conflicting flags"));
    assert!(err.to_string().contains("increase") && err.to_string().contains("decrease"));

    let err = ParseError::InvalidDuration {
        value: "abc".to_string(),
        reason: "unknown format".to_string(),
    };
    assert!(err.to_string().contains("abc"));
    assert!(err.to_string().contains("unknown format"));
}

#[test]
fn test_command_validate_valid_device_path() {
    use std::fs;

    use tempfile::tempdir;

    let temp_dir = tempdir().unwrap();
    let device_path = temp_dir.path().join("test_device");
    fs::create_dir(&device_path).unwrap();

    let command = SlightCommand {
        command: Action::List(ActionList { paths: false }),
        verbose: false,
        device: Some(device_path),
    };

    assert!(command.validate().is_ok());
}

#[test]
fn test_command_validate_invalid_device_path() {
    let command = SlightCommand {
        command: Action::List(ActionList { paths: false }),
        verbose: false,
        device: Some(PathBuf::from("/nonexistent/path")),
    };

    assert!(matches!(
        command.validate(),
        Err(ParseError::InvalidDevicePath { .. })
    ));
}

#[test]
fn test_command_validate_no_device_path() {
    let command = SlightCommand {
        command: Action::List(ActionList { paths: false }),
        verbose: false,
        device: None,
    };

    assert!(command.validate().is_ok());
}

#[test]
fn test_edge_case_percentages() {
    // Test boundary values
    assert_eq!("0.0%".parse::<Value>().unwrap(), Value::Percent(0.0));
    assert_eq!("100.0%".parse::<Value>().unwrap(), Value::Percent(1.0));

    // Test precision
    assert_eq!("33.333%".parse::<Value>().unwrap(), Value::Percent(0.33333));

    // Test just over/under boundaries
    assert!("100.1%".parse::<Value>().is_err());
    assert!("-0.1%".parse::<Value>().is_err());
}

#[test]
fn test_edge_case_absolutes() {
    // Test zero
    assert_eq!("0".parse::<Value>().unwrap(), Value::Absolute(0));

    // Test max u32
    assert_eq!(
        "4294967295".parse::<Value>().unwrap(),
        Value::Absolute(u32::MAX)
    );

    // Test overflow
    assert!("4294967296".parse::<Value>().is_err());
}

#[test]
fn test_edge_case_durations() {
    // Very small duration
    assert_eq!(
        "1ms".parse::<DurationWrapper>().unwrap().0,
        Duration::from_millis(1)
    );

    // Large duration
    assert_eq!(
        "3600s".parse::<DurationWrapper>().unwrap().0,
        Duration::from_secs(3600)
    );

    // Fractional milliseconds
    assert_eq!(
        "0.001s".parse::<DurationWrapper>().unwrap().0,
        Duration::from_millis(1)
    );
}
