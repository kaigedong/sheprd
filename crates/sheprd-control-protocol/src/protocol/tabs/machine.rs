//! Guest operating system, architecture, and capability types shared across
//! local machine management, the control protocol, and remote forwarding.

use serde::{Deserialize, Serialize};
use std::fmt;

/// The operating system running inside a virtual machine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuestOs {
    // keep-sorted start
    Custom,
    Linux,
    #[default]
    Macos,
    Windows,
    // keep-sorted end
}

impl GuestOs {
    /// The OS name as JSON and CLI output spell it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Custom => "custom",
            Self::Linux => "linux",
            Self::Macos => "macos",
            Self::Windows => "windows",
        }
    }

    /// Parses a guest OS flag or wire name.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "custom" => Some(Self::Custom),
            "linux" => Some(Self::Linux),
            "macos" | "mac" => Some(Self::Macos),
            "windows" | "win" => Some(Self::Windows),
            _ => None,
        }
    }
}

impl fmt::Display for GuestOs {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// The CPU architecture of a virtual machine guest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuestArch {
    // keep-sorted start
    #[default]
    Arm64,
    X86_64,
    // keep-sorted end
}

impl GuestArch {
    /// Native CPU architecture of the current host.
    pub const fn host() -> Self {
        if cfg!(target_arch = "aarch64") {
            Self::Arm64
        } else {
            Self::X86_64
        }
    }

    /// The architecture name as JSON and CLI output spell it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Arm64 => "arm64",
            Self::X86_64 => "x86_64",
        }
    }

    /// Parses an architecture name.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "arm64" | "aarch64" => Some(Self::Arm64),
            "x86_64" | "amd64" => Some(Self::X86_64),
            _ => None,
        }
    }
}

impl fmt::Display for GuestArch {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// Lifecycle and display operations supported by a VM's host backend and guest
/// configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineCapabilities {
    /// Whether the VM can suspend to disk and restore later.
    pub save_restore: bool,
    /// Whether the VM accepts a graceful shutdown signal (e.g. ACPI power button).
    pub graceful_shutdown: bool,
    /// Whether the guest display can dynamically follow tab size (`fit`).
    pub dynamic_display: bool,
}

impl MachineCapabilities {
    /// Capabilities of a macOS guest on Apple Virtualization.framework.
    pub const fn macos() -> Self {
        Self {
            save_restore: true,
            graceful_shutdown: true,
            dynamic_display: true,
        }
    }

    /// Capabilities of an ARM64 Linux EFI guest on Apple Virtualization.framework.
    ///
    /// Save/restore is explicitly disabled (restore fails with VZErrorDomain
    /// Code=12 on Linux EFI); quit gracefully shuts down via ACPI and reopen
    /// cold-boots. Display begins in fixed mode.
    pub const fn linux_apple() -> Self {
        Self {
            save_restore: false,
            graceful_shutdown: true,
            dynamic_display: false,
        }
    }

    /// Capabilities of a Linux desktop guest on Linux QEMU/KVM.
    pub const fn linux_kvm() -> Self {
        Self {
            save_restore: false,
            graceful_shutdown: true,
            dynamic_display: false,
        }
    }

    /// Capabilities of a Windows desktop guest on Linux QEMU/KVM.
    pub const fn windows_kvm() -> Self {
        Self {
            save_restore: false,
            graceful_shutdown: true,
            dynamic_display: false,
        }
    }

    /// Capabilities of a user-configured Custom QEMU/KVM guest.
    pub const fn custom_kvm() -> Self {
        Self {
            save_restore: false,
            graceful_shutdown: true,
            dynamic_display: false,
        }
    }
}

impl Default for MachineCapabilities {
    /// Defaults to macOS capabilities so payloads from older hosts remain accurate.
    fn default() -> Self {
        Self::macos()
    }
}
