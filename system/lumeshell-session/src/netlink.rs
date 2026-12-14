use std::io;
use std::mem::{size_of, zeroed};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

const KERNEL_UEVENT_GROUP: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UeventSubsystem {
    PowerSupply,
    Drm,
}

pub struct KernelUeventSocket {
    fd: OwnedFd,
}

impl KernelUeventSocket {
    pub fn open() -> io::Result<Self> {
        let raw = unsafe {
            libc::socket(
                libc::AF_NETLINK,
                libc::SOCK_DGRAM | libc::SOCK_CLOEXEC,
                libc::NETLINK_KOBJECT_UEVENT,
            )
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };

        let mut addr: libc::sockaddr_nl = unsafe { zeroed() };
        addr.nl_family = libc::AF_NETLINK as u16;
        addr.nl_pid = std::process::id();
        addr.nl_groups = KERNEL_UEVENT_GROUP;

        let rc = unsafe {
            libc::bind(
                fd.as_raw_fd(),
                (&addr as *const libc::sockaddr_nl).cast::<libc::sockaddr>(),
                size_of::<libc::sockaddr_nl>() as libc::socklen_t,
            )
        };
        if rc < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { fd })
    }

    pub fn next_relevant(&self) -> io::Result<UeventSubsystem> {
        let mut buf = [0u8; 8192];
        loop {
            let n = unsafe {
                libc::recv(
                    self.fd.as_raw_fd(),
                    buf.as_mut_ptr().cast::<libc::c_void>(),
                    buf.len(),
                    0,
                )
            };
            if n < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err);
            }
            if let Some(subsys) = parse_uevent_subsystem(&buf[..n as usize]) {
                return Ok(subsys);
            }
        }
    }
}

pub fn parse_uevent_subsystem(packet: &[u8]) -> Option<UeventSubsystem> {
    for part in packet.split(|b| *b == 0) {
        if part == b"SUBSYSTEM=power_supply" {
            return Some(UeventSubsystem::PowerSupply);
        }
        if part == b"SUBSYSTEM=drm" {
            return Some(UeventSubsystem::Drm);
        }
    }
    None
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_power_supply_and_drm_uevents() {
        let ac_pkt = b"change@/devices/LNXSYSTM:00/power_supply/AC\0ACTION=change\0SUBSYSTEM=power_supply\0";
        assert_eq!(
            parse_uevent_subsystem(ac_pkt),
            Some(UeventSubsystem::PowerSupply)
        );

        let drm_pkt = b"change@/devices/pci0000:00/drm/card1\0SUBSYSTEM=drm\0HOTPLUG=1\0";
        assert_eq!(parse_uevent_subsystem(drm_pkt), Some(UeventSubsystem::Drm));

        let usb_pkt = b"add@/devices/pci0000:00/usb1\0SUBSYSTEM=usb\0";
        assert_eq!(parse_uevent_subsystem(usb_pkt), None);
    }
}
