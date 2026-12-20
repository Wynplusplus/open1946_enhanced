//! Spawn data of the first replicated objects (`docs/network/objects.md`).

/// Class names.
pub const NET_USER: &str = "com.maddox.il2.net.NetUser";
/// A pilot at a gun of another's aircraft (co-op).
pub const NET_GUNNER: &str = "com.maddox.il2.objects.air.NetGunner";
pub const NET_SERVER_PARAMS: &str = "com.maddox.il2.net.NetServerParams";

fn put255(v: &mut Vec<u8>, s: &str) {
    let b = &s.as_bytes()[..s.len().min(255)];
    v.push(b.len() as u8);
    v.extend_from_slice(b);
}

struct Rd<'a>(&'a [u8], usize);
impl Rd<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let s = self.0.get(self.1..self.1 + n)?;
        self.1 += n;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }
    fn i64(&mut self) -> Option<i64> {
        Some(i64::from_be_bytes(self.take(8)?.try_into().ok()?))
    }
    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }
    fn bool(&mut self) -> Option<bool> {
        Some(self.u8()? != 0)
    }
    fn s255(&mut self) -> Option<String> {
        let n = self.u8()? as usize;
        Some(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
}

/// A user (player) spawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserSpawn {
    pub name: String,
    /// `None` = 255 on the wire.
    pub born_place: Option<u8>,
    pub place: Option<u8>,
    pub first_channel: u16,
    pub track_writer: bool,
    /// Hosts on the route to this user (references), empty for a directly connected one.
    pub path: Vec<u16>,
}

impl UserSpawn {
    pub fn encode(&self) -> Vec<u8> {
        let mut v = Vec::new();
        put255(&mut v, &self.name);
        v.push(self.born_place.unwrap_or(255));
        v.push(self.place.unwrap_or(255));
        v.extend_from_slice(&self.first_channel.to_be_bytes());
        v.push(self.track_writer as u8);
        for r in self.path.iter().rev() {
            v.extend_from_slice(&r.to_be_bytes());
        }
        v
    }

    pub fn parse(d: &[u8]) -> Option<Self> {
        let mut r = Rd(d, 0);
        let name = r.s255()?;
        let opt = |b: u8| (b != 255).then_some(b);
        let born_place = opt(r.u8()?);
        let place = opt(r.u8()?);
        let first_channel = r.u16()?;
        let track_writer = r.bool()?;
        let mut path = Vec::new();
        while let Some(x) = r.u16() {
            path.push(x);
        }
        path.reverse();
        Some(UserSpawn {
            name,
            born_place,
            place,
            first_channel,
            track_writer,
            path,
        })
    }
}

/// Mode bits (`flags & 7`).
pub const MODE_DOGFIGHT: i32 = 0;
pub const MODE_COOP: i32 = 1;
pub const FLAG_DEDICATED: i32 = 8;
pub const FLAG_PROTECTED: i32 = 128;
pub const FLAG_SPEED_BAR: i32 = 4096;
pub const FLAG_EXTRA_OCCLUSION: i32 = 8192;

/// The server parameters object's spawn data.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerParams {
    /// Reference to the server's user object.
    pub host: u16,
    pub flags: i32,
    pub difficulty: i64,
    pub max_users: u8,
    pub name: String,
    pub auto_log_detail: u8,
    pub far_max_lag: f32,
    pub near_max_lag: f32,
    pub cheater_warning_delay: f32,
    pub cheater_warning_num: i32,
    pub disable_statistics: bool,
    pub show_pilot_number: bool,
    pub show_pilot_ping: bool,
    pub show_pilot_name: bool,
    pub show_pilot_score: bool,
    pub show_pilot_army: bool,
    pub show_pilot_ac_designation: bool,
    pub show_pilot_ac_type: bool,
    pub filter_user_names: bool,
    pub refly_kia_delay: i32,
    pub max_allowed_kia: i32,
    pub refly_kia_delay_multiplier: f32,
    pub refly_disabled: bool,
    pub allow_morse_as_text: bool,
    pub show_team_score: bool,
    pub cumulative_team_score: bool,
    pub allow_custom_sounds: bool,
    pub event_log_client: i32,
}

impl ServerParams {
    /// The original's defaults for a dedicated dogfight server.
    pub fn dedicated(host: u16, name: &str, max_users: u8) -> Self {
        ServerParams {
            host,
            flags: FLAG_SPEED_BAR | FLAG_DEDICATED | MODE_DOGFIGHT,
            difficulty: 193_791,
            max_users,
            name: name.into(),
            auto_log_detail: 3,
            far_max_lag: 10.0,
            near_max_lag: 2.0,
            cheater_warning_delay: 10.0,
            cheater_warning_num: 3,
            disable_statistics: false,
            show_pilot_number: true,
            show_pilot_ping: true,
            show_pilot_name: true,
            show_pilot_score: true,
            show_pilot_army: true,
            show_pilot_ac_designation: true,
            show_pilot_ac_type: true,
            filter_user_names: false,
            refly_kia_delay: 0,
            max_allowed_kia: -1,
            refly_kia_delay_multiplier: 0.0,
            refly_disabled: false,
            allow_morse_as_text: true,
            show_team_score: false,
            cumulative_team_score: false,
            allow_custom_sounds: true,
            event_log_client: -1,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&self.flags.to_be_bytes());
        v.extend_from_slice(&self.difficulty.to_be_bytes());
        v.push(self.max_users);
        put255(&mut v, &self.name);
        v.push(self.auto_log_detail);
        for f in [
            self.far_max_lag,
            self.near_max_lag,
            self.cheater_warning_delay,
        ] {
            v.extend_from_slice(&f.to_be_bytes());
        }
        v.extend_from_slice(&self.cheater_warning_num.to_be_bytes());
        for b in [
            self.disable_statistics,
            self.show_pilot_number,
            self.show_pilot_ping,
            self.show_pilot_name,
            self.show_pilot_score,
            self.show_pilot_army,
            self.show_pilot_ac_designation,
            self.show_pilot_ac_type,
            self.filter_user_names,
        ] {
            v.push(b as u8);
        }
        v.extend_from_slice(&self.refly_kia_delay.to_be_bytes());
        v.extend_from_slice(&self.max_allowed_kia.to_be_bytes());
        v.extend_from_slice(&self.refly_kia_delay_multiplier.to_be_bytes());
        for b in [
            self.refly_disabled,
            self.allow_morse_as_text,
            self.show_team_score,
            self.cumulative_team_score,
            self.allow_custom_sounds,
        ] {
            v.push(b as u8);
        }
        v.extend_from_slice(&self.event_log_client.to_be_bytes());
        v.extend_from_slice(&self.host.to_be_bytes());
        v
    }

    pub fn parse(d: &[u8]) -> Option<Self> {
        if d.len() < 2 {
            return None;
        }
        let host = u16::from_be_bytes([d[d.len() - 2], d[d.len() - 1]]);
        let mut r = Rd(&d[..d.len() - 2], 0);
        let mut p = ServerParams {
            host,
            flags: r.i32()?,
            difficulty: r.i64()?,
            max_users: r.u8()?,
            name: r.s255()?,
            auto_log_detail: r.u8()?,
            far_max_lag: r.f32()?,
            near_max_lag: r.f32()?,
            cheater_warning_delay: r.f32()?,
            cheater_warning_num: r.i32()?,
            disable_statistics: r.bool()?,
            show_pilot_number: r.bool()?,
            show_pilot_ping: r.bool()?,
            show_pilot_name: r.bool()?,
            show_pilot_score: r.bool()?,
            show_pilot_army: r.bool()?,
            show_pilot_ac_designation: r.bool()?,
            show_pilot_ac_type: r.bool()?,
            filter_user_names: r.bool()?,
            refly_kia_delay: r.i32()?,
            max_allowed_kia: r.i32()?,
            refly_kia_delay_multiplier: r.f32()?,
            refly_disabled: r.bool()?,
            allow_morse_as_text: r.bool()?,
            show_team_score: r.bool()?,
            cumulative_team_score: r.bool()?,
            allow_custom_sounds: r.bool()?,
            event_log_client: -1,
        };
        if let Some(e) = r.i32() {
            p.event_log_client = e;
        }
        Some(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_spawn_matches_capture() {
        // The original client's user spawn data (after class id and object id).
        let d = b"\x06Tester\xff\xff\x00\x00\x00";
        let u = UserSpawn::parse(d).unwrap();
        assert_eq!(u.name, "Tester");
        assert_eq!((u.born_place, u.place, u.first_channel), (None, None, 0));
        assert!(!u.track_writer && u.path.is_empty());
        assert_eq!(u.encode(), d);
        let routed = UserSpawn {
            path: vec![0x8101, 0x8102],
            ..u
        };
        assert_eq!(UserSpawn::parse(&routed.encode()), Some(routed));
    }

    #[test]
    fn server_params_round_trip() {
        let p = ServerParams::dedicated(0x812c, "OpenIL2 test", 32);
        let d = p.encode();
        // 4+8+1+(1+12)+1+12+4+9+4+4+4+5+4 bytes + host reference.
        assert_eq!(d.len(), 73 + 2);
        assert_eq!(ServerParams::parse(&d), Some(p));
    }
}
