//! append-only plain text log. one event per line:
//!
//! ```text
//! # dosecore log v1
//! 1767254400 dose compound=bpc-157 mg=0.25 site=abdomen-left lot=a1
//! 1767254400 refill lot=a1 contents=bpc-157:5 water_ml=2 expiry=1770000000
//! 1767340800 site_sore site=thigh-left
//! 1767340800 note text=felt%20fine
//! ```
//!
//! values are percent-escaped (space, %, =, :, comma, tabs, newlines) so a
//! line always splits on spaces. unknown keys are ignored so newer files
//! still load. bad lines are skipped and reported, never a panic.

use crate::levels::DoseEvent;
use crate::sites::{Site, SiteLog};
use crate::vial::{Compound, Vial};

pub const HEADER: &str = "# dosecore log v1";

#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Dose {
        at: i64,
        compound: String,
        mg: f64,
        site: Option<Site>,
        lot: Option<String>,
    },
    Refill {
        at: i64,
        lot: String,
        compounds: Vec<Compound>,
        water_ml: f64,
        expiry: Option<i64>,
    },
    SiteSore {
        at: i64,
        site: Site,
    },
    Note {
        at: i64,
        text: String,
    },
}

impl Event {
    pub fn at(&self) -> i64 {
        match self {
            Event::Dose { at, .. }
            | Event::Refill { at, .. }
            | Event::SiteSore { at, .. }
            | Event::Note { at, .. } => *at,
        }
    }
}

#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineError {
    /// 1-based
    pub line: u32,
    pub content: String,
    pub reason: String,
}

#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Parsed {
    pub events: Vec<Event>,
    pub errors: Vec<LineError>,
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            ' ' | '%' | '=' | ':' | ',' | '\t' | '\n' | '\r' => {
                out.push_str(&format!("%{:02X}", c as u32));
            }
            _ => out.push(c),
        }
    }
    out
}

fn unescape(s: &str) -> Result<String, String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .ok_or_else(|| format!("bad escape in {s:?}"))?;
            out.push(hex);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| format!("bad utf-8 in {s:?}"))
}

/// one event as a line, no trailing newline.
pub fn to_line(e: &Event) -> String {
    let mut s = format!("{} ", e.at());
    match e {
        Event::Dose {
            compound,
            mg,
            site,
            lot,
            ..
        } => {
            s.push_str(&format!("dose compound={} mg={mg}", escape(compound)));
            if let Some(site) = site {
                s.push_str(&format!(" site={site}"));
            }
            if let Some(lot) = lot {
                s.push_str(&format!(" lot={}", escape(lot)));
            }
        }
        Event::Refill {
            lot,
            compounds,
            water_ml,
            expiry,
            ..
        } => {
            let contents: Vec<String> = compounds
                .iter()
                .map(|c| format!("{}:{}", escape(&c.name), c.mg))
                .collect();
            s.push_str(&format!(
                "refill lot={} contents={} water_ml={water_ml}",
                escape(lot),
                contents.join(",")
            ));
            if let Some(x) = expiry {
                s.push_str(&format!(" expiry={x}"));
            }
        }
        Event::SiteSore { site, .. } => s.push_str(&format!("site_sore site={site}")),
        Event::Note { text, .. } => s.push_str(&format!("note text={}", escape(text))),
    }
    s
}

/// whole file: header plus one line per event.
pub fn serialize(events: &[Event]) -> String {
    let mut out = String::from(HEADER);
    out.push('\n');
    for e in events {
        out.push_str(&to_line(e));
        out.push('\n');
    }
    out
}

struct Fields<'a>(Vec<(&'a str, &'a str)>);

impl Fields<'_> {
    fn raw(&self, key: &str) -> Option<&str> {
        // last one wins if a key repeats
        self.0
            .iter()
            .rev()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| *v)
    }

    fn req(&self, key: &str) -> Result<&str, String> {
        self.raw(key).ok_or_else(|| format!("missing {key}"))
    }

    fn text(&self, key: &str) -> Result<String, String> {
        unescape(self.req(key)?)
    }

    fn opt_text(&self, key: &str) -> Result<Option<String>, String> {
        self.raw(key).map(unescape).transpose()
    }

    fn amount(&self, key: &str) -> Result<f64, String> {
        parse_amount(self.req(key)?, key)
    }

    fn site(&self) -> Result<Option<Site>, String> {
        self.raw("site")
            .map(|v| Site::parse(v).ok_or_else(|| format!("unknown site {v:?}")))
            .transpose()
    }
}

fn parse_amount(v: &str, key: &str) -> Result<f64, String> {
    match v.parse::<f64>() {
        Ok(x) if x.is_finite() && x > 0.0 => Ok(x),
        _ => Err(format!("{key} must be a positive number, got {v:?}")),
    }
}

fn parse_line(line: &str) -> Result<Event, String> {
    let mut parts = line.split_ascii_whitespace();
    let at_raw = parts.next().ok_or("empty line")?;
    let at: i64 = at_raw
        .parse()
        .map_err(|_| format!("bad timestamp {at_raw:?}"))?;
    let kind = parts.next().ok_or("missing event type")?;
    let mut fields = Vec::new();
    for p in parts {
        let (k, v) = p
            .split_once('=')
            .ok_or_else(|| format!("expected key=value, got {p:?}"))?;
        fields.push((k, v));
    }
    let f = Fields(fields);
    match kind {
        "dose" => Ok(Event::Dose {
            at,
            compound: f.text("compound")?,
            mg: f.amount("mg")?,
            site: f.site()?,
            lot: f.opt_text("lot")?,
        }),
        "refill" => {
            let mut compounds = Vec::new();
            for item in f.req("contents")?.split(',') {
                let (name, mg) = item
                    .split_once(':')
                    .ok_or_else(|| format!("expected name:mg, got {item:?}"))?;
                compounds.push(Compound {
                    name: unescape(name)?,
                    mg: parse_amount(mg, "contents mg")?,
                });
            }
            let expiry = f
                .raw("expiry")
                .map(|v| v.parse().map_err(|_| format!("bad expiry {v:?}")))
                .transpose()?;
            Ok(Event::Refill {
                at,
                lot: f.text("lot")?,
                compounds,
                water_ml: f.amount("water_ml")?,
                expiry,
            })
        }
        "site_sore" => Ok(Event::SiteSore {
            at,
            site: f.site()?.ok_or("missing site")?,
        }),
        "note" => Ok(Event::Note {
            at,
            text: f.text("text")?,
        }),
        other => Err(format!("unknown event type {other:?}")),
    }
}

/// parse a whole log. blank lines and `#` comments are skipped.
pub fn parse(text: &str) -> Parsed {
    let mut out = Parsed::default();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match parse_line(line) {
            Ok(e) => out.events.push(e),
            Err(reason) => out.errors.push(LineError {
                line: i as u32 + 1,
                content: line.to_string(),
                reason,
            }),
        }
    }
    out
}

/// doses of one compound, for `levels`.
pub fn dose_events(events: &[Event], compound: &str) -> Vec<DoseEvent> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Dose {
                at,
                compound: c,
                mg,
                ..
            } if c == compound => Some(DoseEvent { at: *at, mg: *mg }),
            _ => None,
        })
        .collect()
}

/// dose times of one compound, for `schedule::missed` and `adherence`.
pub fn dose_times(events: &[Event], compound: &str) -> Vec<i64> {
    dose_events(events, compound).iter().map(|d| d.at).collect()
}

/// site uses and sore marks, for `sites`.
pub fn site_log(events: &[Event]) -> SiteLog {
    let mut log = SiteLog::new();
    for e in events {
        match e {
            Event::Dose {
                at, site: Some(s), ..
            } => log.record_use(*s, *at),
            Event::SiteSore { at, site } => log.mark_sore(*site, *at),
            _ => {}
        }
    }
    log
}

/// vial `lot` as of its latest refill, minus every later dose drawn from it.
/// doses that would overdraw just empty the vial.
pub fn vial_state(events: &[Event], lot: &str) -> Option<Vial> {
    let mut vial: Option<Vial> = None;
    let mut sorted: Vec<&Event> = events.iter().collect();
    sorted.sort_by_key(|e| e.at());
    for e in sorted {
        match e {
            Event::Refill {
                lot: l,
                compounds,
                water_ml,
                expiry,
                ..
            } if l == lot => {
                let mut v = Vial::new(lot, compounds.clone(), *water_ml);
                v.expiry = *expiry;
                vial = Some(v);
            }
            Event::Dose {
                compound,
                mg,
                lot: Some(l),
                ..
            } if l == lot => {
                if let Some(v) = vial.as_mut() {
                    if let Some(ml) = v.ml_for_compound_mg(compound, *mg) {
                        v.used_ml = (v.used_ml + ml).min(v.water_ml);
                    }
                }
            }
            _ => {}
        }
    }
    vial
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Event> {
        vec![
            Event::Refill {
                at: 100,
                lot: "a1 b".into(),
                compounds: vec![
                    Compound {
                        name: "bpc-157".into(),
                        mg: 5.0,
                    },
                    Compound {
                        name: "odd:name,x".into(),
                        mg: 2.5,
                    },
                ],
                water_ml: 2.0,
                expiry: Some(9_999_999),
            },
            Event::Dose {
                at: 200,
                compound: "bpc-157".into(),
                mg: 0.25,
                site: Some(Site::AbdomenLeft),
                lot: Some("a1 b".into()),
            },
            Event::Dose {
                at: 300,
                compound: "tb-500".into(),
                mg: 2.0,
                site: None,
                lot: None,
            },
            Event::SiteSore {
                at: 400,
                site: Site::ThighRight,
            },
            Event::Note {
                at: 500,
                text: "100% fine = good\nsecond line, ünïcode".into(),
            },
        ]
    }

    #[test]
    fn roundtrip() {
        let ev = sample();
        let text = serialize(&ev);
        assert!(text.starts_with(HEADER));
        assert_eq!(text.lines().count(), ev.len() + 1);
        let p = parse(&text);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        assert_eq!(p.events, ev);
    }

    #[test]
    fn readable_lines() {
        let e = Event::Dose {
            at: 1_767_254_400,
            compound: "bpc-157".into(),
            mg: 0.25,
            site: Some(Site::AbdomenLeft),
            lot: None,
        };
        assert_eq!(
            to_line(&e),
            "1767254400 dose compound=bpc-157 mg=0.25 site=abdomen-left"
        );
    }

    #[test]
    fn empty_input() {
        assert_eq!(parse(""), Parsed::default());
        assert_eq!(parse("\n\n# just a comment\n   \n"), Parsed::default());
        assert_eq!(serialize(&[]), format!("{HEADER}\n"));
    }

    #[test]
    fn corrupt_lines_are_reported_and_skipped() {
        let text = "\
# dosecore log v1
100 dose compound=a mg=1
garbage
200 dose compound=a
300 dose compound=a mg=-1
x dose compound=a mg=1
400 teleport to=mars
500 dose compound=a mg=1 site=elbow
600 note text=%zz
700 dose compound=a mg=nan
800 refill lot=x contents=a water_ml=1
900 dose compound=a mg=2 nokeyvalue
1000 note text=ok\r
1100 dose compound=a mg=3";
        let p = parse(text);
        let ats: Vec<i64> = p.events.iter().map(|e| e.at()).collect();
        assert_eq!(ats, vec![100, 1000, 1100]);
        let lines: Vec<u32> = p.errors.iter().map(|e| e.line).collect();
        assert_eq!(lines, vec![3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        assert!(p.errors[1].reason.contains("missing mg"));
        assert!(p.errors[5].reason.contains("unknown site"));
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let p = parse("100 dose compound=a mg=1 mood=great");
        assert!(p.errors.is_empty());
        assert_eq!(p.events.len(), 1);
    }

    #[test]
    fn truncated_utf8_escape_does_not_panic() {
        let p = parse("1 note text=%C3\n2 note text=abc%\n3 note text=é%");
        assert_eq!(p.errors.len(), 3);
    }

    #[test]
    fn appending_is_just_adding_lines() {
        let ev = sample();
        let mut text = serialize(&ev[..2]);
        for e in &ev[2..] {
            text.push_str(&to_line(e));
            text.push('\n');
        }
        assert_eq!(parse(&text).events, ev);
    }

    #[test]
    fn vial_from_log() {
        let text = "\
1 refill lot=a contents=x:5 water_ml=2
2 dose compound=x mg=0.25 lot=a
3 dose compound=x mg=0.25 lot=a
4 dose compound=x mg=0.25 lot=other
5 dose compound=x mg=0.25";
        let ev = parse(text).events;
        let v = vial_state(&ev, "a").unwrap();
        assert!((v.remaining_ml() - 1.8).abs() < 1e-9);
        assert_eq!(v.doses_left(0.1), 18);
        assert!(vial_state(&ev, "missing").is_none());
        // doses before the refill don't count, a new refill resets
        let text = "\
1 dose compound=x mg=1 lot=a
2 refill lot=a contents=x:5 water_ml=2
3 dose compound=x mg=100 lot=a
4 refill lot=a contents=x:5 water_ml=2
5 dose compound=x mg=1 lot=a";
        let v = vial_state(&parse(text).events, "a").unwrap();
        assert!((v.remaining_ml() - 1.6).abs() < 1e-9);
        // overdraw clamps at empty
        let text = "1 refill lot=a contents=x:5 water_ml=2\n2 dose compound=x mg=100 lot=a";
        let v = vial_state(&parse(text).events, "a").unwrap();
        assert_eq!(v.remaining_ml(), 0.0);
    }

    #[test]
    fn helpers() {
        let ev = sample();
        assert_eq!(dose_times(&ev, "bpc-157"), vec![200]);
        assert_eq!(dose_events(&ev, "tb-500")[0].mg, 2.0);
        assert!(dose_times(&ev, "none").is_empty());
        let log = site_log(&ev);
        assert_eq!(log.uses.len(), 1);
        assert_eq!(log.sore.len(), 1);
    }
}

/// encrypted export. file layout: magic (8 bytes) | nonce (12) | ciphertext.
/// the caller brings the 32 byte key and a fresh random nonce, so the library
/// stays free of os calls. never reuse a nonce with the same key.
#[cfg(feature = "encrypt")]
pub mod crypto {
    use chacha20poly1305::aead::{Aead, KeyInit, Payload};
    use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};

    pub const MAGIC: &[u8; 8] = b"DOSECR01";

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum CryptoError {
        TooShort,
        BadMagic,
        /// wrong key or the file was changed
        Rejected,
        NotUtf8,
    }

    impl std::fmt::Display for CryptoError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(match self {
                CryptoError::TooShort => "file is too short",
                CryptoError::BadMagic => "not a dosecore export",
                CryptoError::Rejected => "wrong key or damaged file",
                CryptoError::NotUtf8 => "decrypted data is not text",
            })
        }
    }

    impl std::error::Error for CryptoError {}

    pub fn encrypt_export(text: &str, key: &[u8; 32], nonce: &[u8; 12]) -> Vec<u8> {
        let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
        let ct = cipher
            .encrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: text.as_bytes(),
                    aad: MAGIC,
                },
            )
            .expect("chacha20poly1305 encrypt has no failure case for in-memory data");
        let mut out = Vec::with_capacity(MAGIC.len() + nonce.len() + ct.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(nonce);
        out.extend_from_slice(&ct);
        out
    }

    pub fn decrypt_export(data: &[u8], key: &[u8; 32]) -> Result<String, CryptoError> {
        // magic + nonce + 16 byte tag
        if data.len() < MAGIC.len() + 12 + 16 {
            return Err(CryptoError::TooShort);
        }
        let (magic, rest) = data.split_at(MAGIC.len());
        if magic != MAGIC {
            return Err(CryptoError::BadMagic);
        }
        let (nonce, ct) = rest.split_at(12);
        let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
        let plain = cipher
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: ct,
                    aad: MAGIC,
                },
            )
            .map_err(|_| CryptoError::Rejected)?;
        String::from_utf8(plain).map_err(|_| CryptoError::NotUtf8)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const KEY: [u8; 32] = [7; 32];
        const NONCE: [u8; 12] = [1; 12];

        #[test]
        fn roundtrip() {
            let text = "# dosecore log v1\n100 note text=hi\n";
            let enc = encrypt_export(text, &KEY, &NONCE);
            assert!(enc.starts_with(MAGIC));
            assert!(!enc.windows(4).any(|w| w == b"note"));
            assert_eq!(decrypt_export(&enc, &KEY).unwrap(), text);
        }

        #[test]
        fn empty_text() {
            let enc = encrypt_export("", &KEY, &NONCE);
            assert_eq!(decrypt_export(&enc, &KEY).unwrap(), "");
        }

        #[test]
        fn wrong_key_and_tampering() {
            let mut enc = encrypt_export("secret", &KEY, &NONCE);
            assert_eq!(decrypt_export(&enc, &[8; 32]), Err(CryptoError::Rejected));
            let last = enc.len() - 1;
            enc[last] ^= 1;
            assert_eq!(decrypt_export(&enc, &KEY), Err(CryptoError::Rejected));
        }

        #[test]
        fn junk_input() {
            assert_eq!(decrypt_export(b"", &KEY), Err(CryptoError::TooShort));
            assert_eq!(decrypt_export(&[0; 64], &KEY), Err(CryptoError::BadMagic));
        }
    }
}
