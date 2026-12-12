//! Point-in-time ownership check for a local browser callback.
//! This does not open a browser, launch Codex, prove its binary provenance,
//! or guarantee that listener ownership cannot change after the check.

use std::{io, mem, net::Ipv4Addr};

const LOOPBACK: Ipv4Addr = Ipv4Addr::LOCALHOST;
const LISTEN: u32 = 2;

#[repr(C)]
struct Row {
    state: u32,
    address: u32,
    port: u32,
    remote_address: u32,
    remote_port: u32,
    owner_pid: u32,
}

#[repr(C)]
struct Table {
    count: u32,
    rows: [Row; 1],
}

const WORD: usize = mem::size_of::<u32>();
const ROW_WORDS: usize = mem::size_of::<Row>() / WORD;
const HEADER_WORDS: usize = mem::offset_of!(Table, rows) / WORD;
const ADDRESS: usize = mem::offset_of!(Row, address) / WORD;
const PORT: usize = mem::offset_of!(Row, port) / WORD;
const STATE: usize = mem::offset_of!(Row, state) / WORD;
const PID: usize = mem::offset_of!(Row, owner_pid) / WORD;

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid TCP listener table")
}

fn matches(words: &[u32], port: u16, expected_pid: u32) -> io::Result<bool> {
    if port == 0 || expected_pid == 0 {
        return Ok(false);
    }
    let count = *words.first().ok_or_else(invalid)? as usize;
    let end = count
        .checked_mul(ROW_WORDS)
        .and_then(|size| size.checked_add(HEADER_WORDS))
        .ok_or_else(invalid)?;
    let rows = words.get(HEADER_WORDS..end).ok_or_else(invalid)?;
    let mut matching = false;
    for row in rows.chunks_exact(ROW_WORDS) {
        let local = Ipv4Addr::from(row[ADDRESS].to_ne_bytes());
        let local_port = u16::from_be(row[PORT] as u16);
        if local_port != port || !(local == LOOPBACK || local.is_unspecified()) {
            continue;
        }
        // Never accept 0.0.0.0, an unexpected owner, or multiple listeners
        // sharing the target endpoint. Unrelated addresses/ports are ignored.
        if local != LOOPBACK || row[STATE] != LISTEN || row[PID] != expected_pid || matching {
            return Ok(false);
        }
        matching = true;
    }
    Ok(matching)
}

#[cfg(windows)]
#[link(name = "iphlpapi")]
unsafe extern "system" {
    #[link_name = "GetExtendedTcpTable"]
    fn get_extended_tcp_table(
        table: *mut std::ffi::c_void,
        size: *mut u32,
        ordered: i32,
        family: u32,
        table_class: i32,
        reserved: u32,
    ) -> u32;
}

/// Check the exact IPv4 loopback endpoint. Pass the PID of a still-held,
/// verified child process, not a PID parsed from a provider message or file.
#[cfg(windows)]
pub fn verify_windows_listener(port: u16, expected_pid: u32) -> io::Result<bool> {
    const IPV4: u32 = 2; // AF_INET
    const PID_LISTENERS: i32 = 3; // TCP_TABLE_OWNER_PID_LISTENER
    const INSUFFICIENT_BUFFER: u32 = 122;
    const MAX_BYTES: usize = 2 * 1024 * 1024;
    let mut byte_count = 0;
    for _ in 0..4 {
        let requested = byte_count as usize;
        if requested > MAX_BYTES {
            return Err(invalid());
        }
        let mut words = vec![0_u32; requested.div_ceil(WORD)];
        let pointer = if words.is_empty() {
            std::ptr::null_mut()
        } else {
            words.as_mut_ptr().cast()
        };
        // SAFETY: size points to a live u32. The buffer, if non-null, is
        // aligned and owns at least the exact advertised byte_count bytes.
        // On success we validate the used byte count and table header/count
        // before exposing any row. This only reads OS socket metadata.
        let result =
            unsafe { get_extended_tcp_table(pointer, &mut byte_count, 0, IPV4, PID_LISTENERS, 0) };
        match result {
            0 => {
                let used = byte_count as usize;
                if used > requested || !used.is_multiple_of(WORD) {
                    return Err(invalid());
                }
                return matches(&words[..used / WORD], port, expected_pid);
            }
            INSUFFICIENT_BUFFER => {
                if byte_count as usize <= requested {
                    return Err(invalid());
                }
            }
            code => return Err(io::Error::from_raw_os_error(code as i32)),
        }
    }
    Err(io::Error::other(
        "TCP listener table changed during verification",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(address: Ipv4Addr, port: u16, pid: u32) -> [u32; 6] {
        [
            LISTEN,
            u32::from_ne_bytes(address.octets()),
            u32::from(port.to_be()),
            0,
            0,
            pid,
        ]
    }

    fn table(entries: &[[u32; 6]]) -> Vec<u32> {
        let mut bytes = vec![entries.len() as u32];
        bytes.extend(entries.iter().flatten());
        bytes
    }

    #[test]
    fn exact_loopback_pid_and_port_are_required() {
        let good = row(LOOPBACK, 1455, 37);
        let other_port = row(LOOPBACK, 1457, 37);
        assert!(matches(&table(&[good, other_port]), 1455, 37).unwrap());
        assert!(!matches(&table(&[good]), 1457, 37).unwrap());
        assert!(!matches(&table(&[good]), 1455, 38).unwrap());
        assert!(!matches(&table(&[good, good]), 1455, 37).unwrap());
        assert!(
            !matches(
                &table(&[good, row(Ipv4Addr::UNSPECIFIED, 1455, 38)]),
                1455,
                37
            )
            .unwrap()
        );
        assert!(
            !matches(
                &table(&[row(Ipv4Addr::new(192, 0, 2, 1), 1455, 37)]),
                1455,
                37
            )
            .unwrap()
        );
    }

    #[test]
    fn refuses_missing_or_truncated_tables() {
        assert!(matches(&[], 1455, 37).is_err());
        assert!(matches(&[2, 123, 456], 1455, 37).is_err());
        assert!(matches(&[u32::MAX], 1455, 37).is_err());
        assert!(!matches(&[0], 1455, 37).unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn windows_kernel_reports_the_owner_of_a_disposable_loopback_listener() {
        // Loopback only, ephemeral port, no accepted connections or data.
        let listener = std::net::TcpListener::bind((LOOPBACK, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let pid = std::process::id();
        assert!(verify_windows_listener(port, pid).unwrap());
        assert!(!verify_windows_listener(port, pid.wrapping_add(1)).unwrap());
        drop(listener);
        // Windows may briefly retain a snapshot after close; poll the exact
        // endpoint without generating traffic or touching any other process.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while verify_windows_listener(port, pid).unwrap() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}
