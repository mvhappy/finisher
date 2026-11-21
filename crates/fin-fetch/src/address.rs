//! The model policy's address check: the same blocks 8B's egress broker refuses
//! (`apps/finisherd/src/plugins/host/egress-address.ts`, sp8 spec §9.3 "Addresses"), so a
//! model URL reaches only a globally reachable unicast address. Refused: loopback, private
//! (RFC 1918, RFC 4193), link-local, CGNAT and Tailscale (100.64.0.0/10), multicast,
//! unspecified, and every other IANA special-purpose block that is not globally reachable or is
//! reserved ("this network", 192.0.0.0/24, the documentation nets, benchmarking, the old 6to4
//! relay anycast, 240.0.0.0/4 with broadcast; in IPv6 everything outside 2000::/3, and inside it
//! 2001::/23, 2001:db8::/32 and 3fff::/20). The IPv6 forms that embed an IPv4 address (mapped,
//! SIIT, compatible, NAT64 and its local-use prefix, 6to4) are checked as that IPv4 address.

use std::net::{IpAddr, Ipv6Addr};

/// Why an address is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivateReason {
    Unspecified,
    Loopback,
    Private,
    LinkLocal,
    Cgnat,
    Multicast,
    Reserved,
}

impl PrivateReason {
    pub fn as_str(self) -> &'static str {
        match self {
            PrivateReason::Unspecified => "unspecified",
            PrivateReason::Loopback => "loopback",
            PrivateReason::Private => "private",
            PrivateReason::LinkLocal => "linkLocal",
            PrivateReason::Cgnat => "cgnat",
            PrivateReason::Multicast => "multicast",
            PrivateReason::Reserved => "reserved",
        }
    }
}

const fn v4(a: u8, b: u8, c: u8, d: u8) -> u32 {
    u32::from_be_bytes([a, b, c, d])
}

const V4_RULES: [(u32, u32, PrivateReason); 15] = [
    (v4(0, 0, 0, 0), 8, PrivateReason::Unspecified),
    (v4(127, 0, 0, 0), 8, PrivateReason::Loopback),
    (v4(10, 0, 0, 0), 8, PrivateReason::Private),
    (v4(172, 16, 0, 0), 12, PrivateReason::Private),
    (v4(192, 168, 0, 0), 16, PrivateReason::Private),
    (v4(169, 254, 0, 0), 16, PrivateReason::LinkLocal),
    (v4(100, 64, 0, 0), 10, PrivateReason::Cgnat),
    (v4(224, 0, 0, 0), 4, PrivateReason::Multicast),
    (v4(240, 0, 0, 0), 4, PrivateReason::Reserved),
    (v4(192, 0, 0, 0), 24, PrivateReason::Reserved),
    (v4(192, 0, 2, 0), 24, PrivateReason::Reserved),
    (v4(198, 51, 100, 0), 24, PrivateReason::Reserved),
    (v4(203, 0, 113, 0), 24, PrivateReason::Reserved),
    (v4(198, 18, 0, 0), 15, PrivateReason::Reserved),
    (v4(192, 88, 99, 0), 24, PrivateReason::Reserved),
];

fn check_v4(n: u32) -> Option<PrivateReason> {
    V4_RULES.iter().find_map(|&(base, bits, reason)| {
        let mask = if bits == 0 {
            0
        } else {
            u32::MAX << (32 - bits)
        };
        (n & mask == base).then_some(reason)
    })
}

fn embedded(hi: u16, lo: u16) -> u32 {
    (u32::from(hi) << 16) | u32::from(lo)
}

fn check_v6(ip: &Ipv6Addr) -> Option<PrivateReason> {
    let [a, b, c, d, e, f, h, l] = ip.segments();
    let zero5 = a == 0 && b == 0 && c == 0 && d == 0 && e == 0;
    if zero5 && f == 0 {
        return match (h, l) {
            (0, 0) => Some(PrivateReason::Unspecified),
            (0, 1) => Some(PrivateReason::Loopback),
            // IPv4-compatible `::a.b.c.d` (deprecated).
            _ => Some(check_v4(embedded(h, l)).unwrap_or(PrivateReason::Reserved)),
        };
    }
    if zero5 && f == 0xffff {
        return check_v4(embedded(h, l)); // mapped `::ffff:a.b.c.d`
    }
    if a == 0 && b == 0 && c == 0 && d == 0 && e == 0xffff && f == 0 {
        return check_v4(embedded(h, l)); // SIIT `::ffff:0:a.b.c.d`
    }
    if a == 0x64 && b == 0xff9b && c == 0 && d == 0 && e == 0 && f == 0 {
        return check_v4(embedded(h, l)); // NAT64 well-known prefix
    }
    if a == 0x64 && b == 0xff9b && c == 1 {
        return Some(check_v4(embedded(h, l)).unwrap_or(PrivateReason::Private));
    }
    if a == 0x2002 {
        return check_v4(embedded(b, c)); // 6to4
    }
    if a & 0xfe00 == 0xfc00 {
        return Some(PrivateReason::Private); // fc00::/7
    }
    if a & 0xffc0 == 0xfe80 {
        return Some(PrivateReason::LinkLocal);
    }
    if a & 0xffc0 == 0xfec0 {
        return Some(PrivateReason::Private); // site-local
    }
    if a & 0xff00 == 0xff00 {
        return Some(PrivateReason::Multicast);
    }
    if a & 0xe000 != 0x2000 {
        return Some(PrivateReason::Reserved); // outside 2000::/3
    }
    if (a == 0x2001 && b < 0x0200) || (a == 0x2001 && b == 0x0db8) || a & 0xfff0 == 0x3ff0 {
        return Some(PrivateReason::Reserved);
    }
    None
}

/// Why `ip` may not be connected to, or `None` for a public unicast address.
pub fn private_reason(ip: IpAddr) -> Option<PrivateReason> {
    match ip {
        IpAddr::V4(v) => check_v4(u32::from(v)),
        IpAddr::V6(v) => check_v6(&v),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn reason(s: &str) -> Option<&'static str> {
        private_reason(s.parse().unwrap()).map(PrivateReason::as_str)
    }

    #[test]
    fn refuses_every_special_purpose_block() {
        for (addr, why) in [
            ("0.0.0.0", "unspecified"),
            ("0.1.2.3", "unspecified"),
            ("127.0.0.1", "loopback"),
            ("10.1.2.3", "private"),
            ("172.16.0.1", "private"),
            ("172.31.255.255", "private"),
            ("192.168.1.1", "private"),
            ("169.254.169.254", "linkLocal"),
            ("100.64.0.1", "cgnat"),
            ("100.127.255.255", "cgnat"),
            ("224.0.0.1", "multicast"),
            ("240.0.0.1", "reserved"),
            ("255.255.255.255", "reserved"),
            ("192.0.0.8", "reserved"),
            ("192.0.2.1", "reserved"),
            ("198.51.100.1", "reserved"),
            ("203.0.113.1", "reserved"),
            ("198.18.0.1", "reserved"),
            ("198.19.255.255", "reserved"),
            ("192.88.99.1", "reserved"),
            ("::", "unspecified"),
            ("::1", "loopback"),
            ("::ffff:127.0.0.1", "loopback"),
            ("::ffff:10.0.0.1", "private"),
            ("::ffff:0:192.168.0.1", "private"),
            ("::10.0.0.1", "private"),
            ("64:ff9b::7f00:1", "loopback"),
            ("64:ff9b:1::808:808", "private"),
            ("2002:7f00:1::", "loopback"),
            ("fc00::1", "private"),
            ("fd7a:115c:a1e0::1", "private"),
            ("fe80::1", "linkLocal"),
            ("fec0::1", "private"),
            ("ff02::1", "multicast"),
            ("100::1", "reserved"),
            ("2001::1", "reserved"),
            ("2001:10::1", "reserved"),
            ("2001:db8::1", "reserved"),
            ("3fff::1", "reserved"),
        ] {
            assert_eq!(reason(addr), Some(why), "{addr}");
        }
    }

    #[test]
    fn admits_public_unicast() {
        for addr in [
            "1.1.1.1",
            "8.8.8.8",
            "172.32.0.1",
            "100.128.0.1",
            "198.20.0.1",
            "::ffff:1.1.1.1",
            "2606:4700::1111",
            "2a00:1450::1",
            "2002:0101:0101::",
        ] {
            assert_eq!(reason(addr), None, "{addr}");
        }
        assert_eq!(private_reason(Ipv4Addr::new(9, 9, 9, 9).into()), None);
    }
}
