//! The TCP ports a tab's processes listen on, so its row can say ":3000"
//! for the dev server it runs: the rules, as plain functions over what each
//! system reads its own way (/proc/net/tcp on Linux, libproc's socket info
//! on macOS, GetExtendedTcpTable on Windows), so the tests on Linux cover
//! all three. Nothing here connects to anything.

use std::collections::HashSet;

// Ports from here up are the ones a system hands out when a program asks
// for any free port (Linux starts its range at 32768, macOS and Windows at
// 49152): a language server, a debugger or an MCP server talking to its
// agent, never a page to open. A dev server is given a port of its own.
pub const PICKED_BY_SYSTEM: u16 = 32768;

// What a row shows of the ports a tab's processes listen on: each once,
// lowest first, without the ones the system picked.
pub fn shown(ports: impl IntoIterator<Item = u16>) -> Vec<u16> {
    let mut ports: Vec<u16> = ports
        .into_iter()
        .filter(|&port| port != 0 && port < PICKED_BY_SYSTEM)
        .collect();
    ports.sort_unstable();
    ports.dedup();
    ports
}

// Linux.

// The socket a /proc/PID/fd entry links to: "socket:[12345]" names the
// inode /proc/net/tcp lists it under.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn linux_socket(link: &str) -> Option<u64> {
    link.strip_prefix("socket:[")?
        .strip_suffix(']')?
        .parse()
        .ok()
}

// The ports listened on in /proc/net/tcp or tcp6 by the sockets in
// `inodes`. Each line after the header is "sl local rem st ... inode", the
// local address as hex "ADDR:PORT" and st 0A for LISTEN.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn linux_listening(table: &str, inodes: &HashSet<u64>) -> Vec<u16> {
    const LISTEN: &str = "0A";
    table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let (local, state, inode) = (fields.get(1)?, fields.get(3)?, fields.get(9)?);
            if *state != LISTEN || !inodes.contains(&inode.parse().ok()?) {
                return None;
            }
            let (_, port) = local.rsplit_once(':')?;
            u16::from_str_radix(port, 16).ok()
        })
        .collect()
}

// macOS.

// The port a socket proc_pidfdinfo described is listening on, if it is a
// TCP socket in LISTEN: its kind (soi_kind), TCP state (tcpsi_state) and
// local port (insi_lport, in network byte order in an int).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn mac_listening(kind: i32, state: i32, local_port: i32) -> Option<u16> {
    // SOCKINFO_TCP and TSI_S_LISTEN in sys/proc_info.h.
    const SOCKINFO_TCP: i32 = 2;
    const TSI_S_LISTEN: i32 = 1;
    (kind == SOCKINFO_TCP && state == TSI_S_LISTEN).then(|| u16::from_be(local_port as u16))
}

// Windows.

// The ports in GetExtendedTcpTable's listeners (TCP_TABLE_OWNER_PID_LISTENER)
// owned by the processes in `members`: each row's owning pid and its
// dwLocalPort, whose low 16 bits are the port in network byte order.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn windows_listening(rows: &[(u32, u32)], members: &[u32]) -> Vec<u16> {
    rows.iter()
        .filter(|(pid, _)| members.contains(pid))
        .map(|&(_, port)| u16::from_be(port as u16))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_shows_each_port_once_lowest_first_without_the_systems() {
        assert_eq!(shown([5173, 3000, 3000, 8080]), vec![3000, 5173, 8080]);
        // A language server or a debugger on a port it asked the system
        // for says nothing.
        assert_eq!(shown([3000, 32768, 49152, 61000]), vec![3000]);
        assert_eq!(shown([32767]), vec![32767]);
        assert_eq!(shown([0]), Vec::<u16>::new());
        assert_eq!(shown([]), Vec::<u16>::new());
    }

    #[test]
    fn a_socket_link_names_its_inode_and_nothing_else_does() {
        assert_eq!(linux_socket("socket:[48213]"), Some(48213));
        assert_eq!(linux_socket("pipe:[48213]"), None);
        assert_eq!(linux_socket("/home/me/socket:[1]"), None);
        assert_eq!(linux_socket("socket:[]"), None);
        assert_eq!(linux_socket("socket:[12"), None);
    }

    // Lines as the kernel writes them, trimmed of the columns after inode.
    const TCP: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000:0BB8 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 48213 1 0000000000000000 100 0 0 10 0
   1: 0100007F:1435 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 48214 1 0000000000000000 100 0 0 10 0
   2: 0100007F:0BB8 0100007F:D2F0 01 00000000:00000000 00:00000000 00000000  1000        0 48215 1 0000000000000000 20 4 30 10 -1
   3: 00000000:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 999 1 0000000000000000 100 0 0 10 0
";

    const TCP6: &str = "  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000000000000000000001000000:1435 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 50001 1 0000000000000000 100 0 0 10 0
";

    #[test]
    fn only_the_tabs_own_listening_sockets_count_on_linux() {
        let tab: HashSet<u64> = [48213, 48214, 48215, 50001].into();
        // 48215 is a connection the server accepted, not a listener, and
        // 999 belongs to some other program.
        assert_eq!(linux_listening(TCP, &tab), vec![3000, 5173]);
        assert_eq!(linux_listening(TCP6, &tab), vec![5173]);
        assert_eq!(linux_listening(TCP, &HashSet::new()), Vec::<u16>::new());
        assert_eq!(linux_listening("", &tab), Vec::<u16>::new());
        assert_eq!(
            linux_listening("header\ngarbage line\n", &tab),
            Vec::<u16>::new()
        );
    }

    #[test]
    fn a_mac_socket_counts_only_as_a_tcp_listener() {
        let port = |p: u16| i32::from(p.to_be());
        assert_eq!(mac_listening(2, 1, port(3000)), Some(3000));
        // Connected, or a UDP or unix socket.
        assert_eq!(mac_listening(2, 4, port(3000)), None);
        assert_eq!(mac_listening(1, 1, port(3000)), None);
        assert_eq!(mac_listening(3, 1, port(3000)), None);
    }

    #[test]
    fn a_windows_listener_counts_only_for_a_process_in_the_tab() {
        let port = |p: u16| u32::from(p.to_be());
        let rows = [(40, port(3000)), (41, port(5173)), (99, port(8080))];
        assert_eq!(windows_listening(&rows, &[40, 41]), vec![3000, 5173]);
        assert_eq!(windows_listening(&rows, &[7]), Vec::<u16>::new());
        // The high bits of dwLocalPort are left undefined.
        assert_eq!(
            windows_listening(&[(1, 0xABCD_0000 | port(80))], &[1]),
            vec![80]
        );
    }
}
