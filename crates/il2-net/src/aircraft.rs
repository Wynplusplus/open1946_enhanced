//! An aircraft's spawn data in a running game (`docs/network/relay.md`, "Aircraft spawn data").

/// The spawn data of a pilot's aircraft (`NetAircraft` replicated to a channel).
#[derive(Clone, Debug, PartialEq)]
pub struct AircraftSpawn {
    /// Coop missions' aircraft (they have no army byte).
    pub coop: bool,
    pub army: u8,
    /// Fuel as a fraction of the maximum.
    pub fuel: f32,
    pub number_on: bool,
    /// The aircraft's network name.
    pub name: String,
    /// The loadout name.
    pub weapons: String,
    pub pos: [f32; 3],
    /// Azimuth, tangage, kren (degrees, the runtime's `Orient` getters).
    pub orient: [f32; 3],
    pub speed: [f32; 3],
    /// Damage levels of the even-numbered parts (one byte per pair of parts).
    pub damage: [u8; 22],
    /// Parts still attached (bit n = part n).
    pub operate: i64,
    /// Bits 0–3 propellers hit, bit 4 gun pods off.
    pub prop: u8,
    /// The rest as sent (weapon states, aircraft state): aircraft-specific.
    pub rest: Vec<u8>,
    /// The pilot's user (reference).
    pub user: u16,
}

fn s255(b: &[u8], p: &mut usize) -> Option<String> {
    let n = *b.get(*p)? as usize;
    let s = b.get(*p + 1..*p + 1 + n)?;
    *p += 1 + n;
    Some(String::from_utf8_lossy(s).into_owned())
}

fn put255(v: &mut Vec<u8>, s: &str) {
    let b = &s.as_bytes()[..s.len().min(255)];
    v.push(b.len() as u8);
    v.extend_from_slice(b);
}

impl AircraftSpawn {
    pub fn parse(b: &[u8]) -> Option<Self> {
        if b.len() < 2 {
            return None;
        }
        let (body, user) = b.split_at(b.len() - 2);
        let user = u16::from_be_bytes([user[0], user[1]]);
        let coop = body.first()? & 1 == 1;
        let mut p = 1;
        let army = if coop {
            0
        } else {
            p += 1;
            *body.get(1)?
        };
        let f32_at = |p: usize| -> Option<f32> {
            Some(f32::from_be_bytes(body.get(p..p + 4)?.try_into().ok()?))
        };
        let fuel = f32_at(p)?;
        let number_on = *body.get(p + 4)? != 0;
        p += 5;
        let name = s255(body, &mut p)?;
        let weapons = s255(body, &mut p)?;
        let mut v = [0f32; 9];
        for (i, x) in v.iter_mut().enumerate() {
            *x = f32_at(p + 4 * i)?;
        }
        p += 36;
        let damage: [u8; 22] = body.get(p..p + 22)?.try_into().ok()?;
        p += 22;
        let operate = i64::from_be_bytes(body.get(p..p + 8)?.try_into().ok()?);
        let prop = *body.get(p + 8)?;
        p += 9;
        Some(AircraftSpawn {
            coop,
            army,
            fuel,
            number_on,
            name,
            weapons,
            pos: [v[0], v[1], v[2]],
            orient: [v[3], v[4], v[5]],
            speed: [v[6], v[7], v[8]],
            damage,
            operate,
            prop,
            rest: body[p..].to_vec(),
            user,
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut b = vec![self.coop as u8];
        if !self.coop {
            b.push(self.army);
        }
        b.extend_from_slice(&self.fuel.to_be_bytes());
        b.push(self.number_on as u8);
        put255(&mut b, &self.name);
        put255(&mut b, &self.weapons);
        for v in self.pos.iter().chain(&self.orient).chain(&self.speed) {
            b.extend_from_slice(&v.to_be_bytes());
        }
        b.extend_from_slice(&self.damage);
        b.extend_from_slice(&self.operate.to_be_bytes());
        b.push(self.prop);
        b.extend_from_slice(&self.rest);
        b.extend_from_slice(&self.user.to_be_bytes());
        b
    }

    /// A fresh, undamaged aircraft (nothing after the propeller byte: the receiver keeps its
    /// own defaults for the aircraft-specific rest).
    #[allow(clippy::too_many_arguments)]
    pub fn fresh(
        army: u8,
        name: &str,
        weapons: &str,
        fuel: f32,
        pos: [f32; 3],
        orient: [f32; 3],
        speed: [f32; 3],
        user: u16,
    ) -> Self {
        AircraftSpawn {
            coop: false,
            army,
            fuel,
            number_on: true,
            name: name.to_owned(),
            weapons: weapons.to_owned(),
            pos,
            orient,
            speed,
            damage: [0; 22],
            operate: -1,
            prop: 0,
            rest: Vec::new(),
            user,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_data_round_trips() {
        let mut a = AircraftSpawn::fresh(
            1,
            "Tester",
            "default",
            1.0,
            [1.0, 2.0, 3.0],
            [241.0, 0.0, 0.0],
            [0.0; 3],
            0x81ae,
        );
        a.rest = vec![9, 8, 7];
        let b = a.encode();
        assert_eq!(b[0], 0);
        assert_eq!(&b[b.len() - 2..], &[0x81, 0xae]);
        assert_eq!(AircraftSpawn::parse(&b), Some(a));
    }
}
