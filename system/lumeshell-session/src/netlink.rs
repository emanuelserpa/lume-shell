use std::io;
use std::mem::{size_of, zeroed};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

const AF_NETLINK: i32 = 16;
const SOCK_DGRAM: i32 = 2;
const SOCK_CLOEXEC: i32 = 0o2000000;
const NETLINK_KOBJECT_UEVENT: i32 = 15;
const KERNEL_UEVENT_GROUP: u32 = 1;

#[repr(C)]
struct SockAddrNl {
    nl_family: u16,
    nl_pad: u16,
    nl_pid: u32,
    nl_groups: u32,
}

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
        let raw = unsafe { socket(AF_NETLINK, SOCK_DGRAM | SOCK_CLOEXEC, NETLINK_KOBJECT_UEVENT) };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };

        let mut addr: SockAddrNl = unsafe { zeroed() };
        addr.nl_family = AF_NETLINK as u16;
        addr.nl_pid = std::process::id();
        addr.nl_groups = KERNEL_UEVENT_GROUP;

        let rc = unsafe {
            bind(
                fd.as_raw_fd(),
                (&addr as *const SockAddrNl).cast::<u8>(),
                size_of::<SockAddrNl>() as u32,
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
            let n = unsafe { recv(self.fd.as_raw_fd(), buf.as_mut_ptr(), buf.len(), 0) };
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

extern "C" {
    fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
    fn bind(sockfd: i32, addr: *const u8, addrlen: u32) -> i32;
    fn recv(sockfd: i32, buf: *mut u8, len: usize, flags: i32) -> isize;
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
