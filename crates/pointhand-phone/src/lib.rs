// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! PointHand's phone layer.
//!
//! Android phones are driven through Google's `adb` (platform-tools), which
//! PointHand never bundles: it uses an adb the user already has, or one the
//! app downloads from Google after showing Google's terms. Every call goes
//! through [`AdbRunner`], so tests use [`fake::FakeAdb`] instead of a phone.
//!
//! This crate only talks to the phone. Whether an action may run (R0–R3,
//! confirmation cards, Fluid or Careful) is decided by `pointhand-agent`'s
//! phone policy before any of these functions is called.

pub mod adb;
pub mod devices;
pub mod fake;
pub mod input;
pub mod manina;
pub mod phone;
pub mod ui;

pub use adb::{locate_adb, AdbOutput, AdbRunner, Env, ProcessAdb};
pub use devices::{parse_devices, Device};
pub use input::{key_code, KEY_NAMES};
pub use phone::{Phone, Screenshot};
pub use ui::{parse_ui_dump, Target, UiNode};

use std::fmt;

/// Everything that can go wrong talking to a phone, with a next step for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PhoneError {
    /// No adb found: point to Settings → Phones → Download platform-tools.
    AdbNotFound,
    /// No phone connected and authorised.
    NoDevice,
    /// More than one phone: the caller must pick one by serial.
    ManyDevices(Vec<String>),
    /// The phone is connected but has not allowed this computer yet.
    Unauthorized(String),
    /// The serial is not connected, or offline.
    NotConnected(String),
    /// A bad argument, refused before anything reached the phone.
    InvalidArgument(String),
    /// adb ran longer than allowed and was stopped.
    Timeout,
    /// adb (or the command on the phone) failed.
    Failed(String),
}

impl fmt::Display for PhoneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AdbNotFound => write!(
                f,
                "adb not found: open PointHand Settings → Phones → Download platform-tools, or install Android platform-tools and add adb to PATH (or set POINTHAND_ADB)"
            ),
            Self::NoDevice => write!(
                f,
                "no phone connected: turn on USB debugging (Settings → Developer options), plug the phone in and tap Allow, or pair it over Wireless debugging"
            ),
            Self::ManyDevices(list) => write!(
                f,
                "several phones are connected ({}): pass serial to pick one",
                list.join(", ")
            ),
            Self::Unauthorized(s) => write!(
                f,
                "{s} has not allowed this computer yet: unlock the phone and tap Allow on the USB debugging prompt"
            ),
            Self::NotConnected(s) => write!(f, "{s} is not connected (see phone_list_devices)"),
            Self::InvalidArgument(m) => write!(f, "{m}"),
            Self::Timeout => write!(f, "adb did not answer in time and was stopped"),
            Self::Failed(m) => write!(f, "adb failed: {m}"),
        }
    }
}

impl std::error::Error for PhoneError {}

pub type Result<T> = std::result::Result<T, PhoneError>;
