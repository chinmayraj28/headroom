//! Traffic counters of the physical network interfaces.

use super::ffi;
use crate::model::Network;
use std::ffi::{CStr, c_int};
use std::mem::{MaybeUninit, size_of};
use std::ptr;

#[derive(Default)]
pub struct NetworkMeter {
    interfaces: Vec<Interface>,
}

struct Interface {
    index: c_int,
    down: Counter,
    up: Counter,
}

/// An interface counter that keeps climbing when the kernel's one starts over.
struct Counter {
    raw: u64,
    total: u64,
}

impl Counter {
    fn new(raw: u64) -> Counter {
        Counter { raw, total: raw }
    }

    /// Returns how much was added since the last update.
    fn update(&mut self, raw: u64) -> u64 {
        const WRAP: u64 = 1 << 32;
        let delta = if raw >= self.raw {
            raw - self.raw
        } else if self.raw < WRAP && raw + WRAP - self.raw < WRAP / 2 {
            raw + WRAP - self.raw // a 32-bit counter rolled over
        } else {
            raw // the interface was reset
        };
        self.raw = raw;
        self.total += delta;
        delta
    }
}

impl NetworkMeter {
    pub fn sample(&mut self, seconds: f64) -> Network {
        let (mut down, mut up) = (0, 0);
        for index in 1..=interface_count() {
            let Some((raw_down, raw_up)) = physical_interface_bytes(index) else {
                continue;
            };
            match self.interfaces.iter_mut().find(|i| i.index == index) {
                Some(interface) => {
                    down += interface.down.update(raw_down);
                    up += interface.up.update(raw_up);
                }
                None => {
                    self.interfaces.push(Interface { index, down: Counter::new(raw_down), up: Counter::new(raw_up) })
                }
            }
        }
        Network {
            down: down as f64 / seconds,
            up: up as f64 / seconds,
            total_down: self.interfaces.iter().map(|i| i.down.total).sum(),
            total_up: self.interfaces.iter().map(|i| i.up.total).sum(),
        }
    }
}

fn interface_count() -> c_int {
    let mut mib = [libc::CTL_NET, libc::PF_LINK, libc::NETLINK_GENERIC, libc::IFMIB_SYSTEM, libc::IFMIB_IFCOUNT];
    // SAFETY: any bits make an integer.
    unsafe { sysctl::<c_int>(&mut mib) }.unwrap_or(0)
}

/// Bytes received and sent by an interface, or `None` if it is not hardware.
/// Tunnels and bridges are left out: their traffic also crosses a real interface.
///
/// The better known `NET_RT_IFLIST2` is no use here, because the kernel cuts its
/// byte counts to 32 bits and rounds them to 1 KB for third-party programs.
fn physical_interface_bytes(index: c_int) -> Option<(u64, u64)> {
    let mut mib =
        [libc::CTL_NET, libc::PF_LINK, libc::NETLINK_GENERIC, libc::IFMIB_IFDATA, index, libc::IFDATA_GENERAL];
    // SAFETY: `ifmibdata` is plain integers and character arrays.
    let info = unsafe { sysctl::<libc::ifmibdata>(&mut mib) }?;
    let name = info.ifmd_name.map(|c| c as u8);
    let name = CStr::from_bytes_until_nul(&name).ok()?.to_bytes();
    let physical = name.starts_with(b"en") || name.starts_with(b"pdp_ip");
    physical.then_some((info.ifmd_data.ifi_ibytes, info.ifmd_data.ifi_obytes))
}

/// # Safety
/// Every bit pattern must be a valid `T`.
unsafe fn sysctl<T: Copy>(mib: &mut [c_int]) -> Option<T> {
    let mut value = MaybeUninit::<T>::uninit();
    let mut len = size_of::<T>();
    // SAFETY: both lengths match their buffers; the caller vouches for the contents.
    unsafe {
        let rc =
            ffi::sysctl(mib.as_mut_ptr(), mib.len() as u32, value.as_mut_ptr().cast(), &mut len, ptr::null_mut(), 0);
        (rc == 0 && len == size_of::<T>()).then(|| value.assume_init())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_survive_wrapping_and_resets() {
        let mut c = Counter::new(4_294_967_000);
        assert_eq!(c.update(4_294_967_200), 200);
        assert_eq!(c.update(104), 200);
        assert_eq!(c.total, 4_294_967_400);

        let mut c = Counter::new(10_000_000_000);
        assert_eq!(c.update(500), 500);
        assert_eq!(c.total, 10_000_000_500);
    }
}
