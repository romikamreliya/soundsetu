//! The microphones and speakers of this device, and which of them is used.
//!
//! A PC uses the speaker that is chosen in Windows, so choosing one here changes Windows. Phones
//! have no such setting. They start with "Automatic": Android takes a headset if there is one. A
//! chosen port that was unplugged is used again when it comes back.

use serde::{Deserialize, Serialize};
use soundsetu_audio::device;
use soundsetu_protocol::AudioPort;

/// PC apps hear what is played into this speaker ...
pub const CABLE_IN: &str = "CABLE Input";
/// ... from this microphone.
const CABLE_OUT: &str = "CABLE Output";
/// Windows puts a second name in brackets behind it, always.
const CABLE_MAKER: &str = "VB-Audio Virtual Cable";
const ORIGINAL_NAME: Name = (CABLE_OUT, CABLE_MAKER);
/// The name that users find more easily in the lists of other apps.
const OUR_NAME: Name = ("SoundSetu", "Virtual Cable");
const AUTO_MIC: &str = "auto-mic";
const AUTO_SPEAKER: &str = "auto-speaker";

/// What the user chose, by id. `None`: nothing yet, or "Automatic".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub mic: Option<String>,
    pub speaker: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ports {
    /// For the user.
    pub list: Vec<AudioPort>,
    /// Phone: what Android calls each port at the moment.
    numbers: Vec<(String, i32)>,
    /// PC: VB-CABLE's microphone.
    pub cable_out: Option<String>,
    /// PC: what other apps call it, without the part in brackets.
    pub cable_name: String,
    /// PC: the name it should get, if it needs one. Names the user gave are left alone.
    pub new_cable_name: Option<Name>,
    /// PC: VB-CABLE is installed.
    pub has_cable: bool,
    /// PC: Windows plays into VB-CABLE instead of a speaker.
    pub plays_into_cable: bool,
}

/// PC: ask Windows. This takes some milliseconds. `mic` is the default microphone to assume, for
/// when SoundSetu has changed it.
pub fn on_pc(choice: &Choice, mic: Option<String>) -> Ports {
    let mic = mic.or_else(|| device::default_port(true));
    let all = device::ports().unwrap_or_default();
    sort_out(all, choice, mic, device::default_port(false))
}

/// VB-CABLE's microphone gets its own name back. For uninstalling SoundSetu.
pub fn give_cable_its_name() -> anyhow::Result<()> {
    for p in device::ports()?.iter().filter(|p| is_cable_out(p)) {
        if let Some((name, maker)) = new_name(&p.name, ORIGINAL_NAME) {
            crate::pc::rename(p.id.trim_start_matches(crate::node::WASAPI), name, maker)?;
        }
    }
    Ok(())
}

type Name = (&'static str, &'static str);

fn full((name, driver): Name) -> String {
    format!("{name} ({driver})")
}

fn is_cable_out(port: &AudioPort) -> bool {
    let original = [CABLE_OUT, CABLE_MAKER];
    port.is_input && (original.iter().any(|n| port.name.contains(n)) || port.name == full(OUR_NAME))
}

/// `wanted`, unless VB-CABLE's microphone has that name or the user gave it another one.
fn new_name(now: &str, wanted: Name) -> Option<Name> {
    let known = [ORIGINAL_NAME, (OUR_NAME.0, CABLE_MAKER), OUR_NAME];
    (now != full(wanted) && known.iter().any(|n| now == full(*n))).then_some(wanted)
}

fn sort_out(
    all: Vec<AudioPort>,
    choice: &Choice,
    default_mic: Option<String>,
    default_speaker: Option<String>,
) -> Ports {
    let (cables, mut list): (Vec<_>, Vec<_>) = all
        .into_iter()
        .partition(|p| p.name.contains("CABLE") || is_cable_out(p));
    let here = |id: &String| list.iter().any(|p| p.is_input && p.id == *id);
    let first = || list.iter().find(|p| p.is_input).map(|p| p.id.clone());
    let mic = [&choice.mic, &default_mic]
        .into_iter()
        .flatten()
        .find(|id| here(id))
        .cloned()
        .or_else(first);
    for p in &mut list {
        let used = if p.is_input { &mic } else { &default_speaker };
        p.chosen = used.as_ref() == Some(&p.id);
    }
    let cable_out = cables.iter().find(|p| is_cable_out(p));
    let name = cable_out.and_then(|p| p.name.split(" (").next());
    Ports {
        cable_out: cable_out.map(|p| p.id.clone()),
        cable_name: name.unwrap_or(CABLE_OUT).into(),
        new_cable_name: cable_out.and_then(|p| new_name(&p.name, OUR_NAME)),
        has_cable: cables
            .iter()
            .any(|p| !p.is_input && p.name.contains(CABLE_IN)),
        plays_into_cable: cables
            .iter()
            .any(|p| Some(&p.id) == default_speaker.as_ref()),
        numbers: Vec::new(),
        list,
    }
}

/// Phone: what Android found, each port with its number.
pub fn on_phone(found: Vec<(AudioPort, i32)>, choice: &Choice) -> Ports {
    let numbers = found.iter().map(|(p, n)| (p.id.clone(), *n)).collect();
    let mut list = Vec::new();
    for (is_input, id, choice) in [
        (true, AUTO_MIC, &choice.mic),
        (false, AUTO_SPEAKER, &choice.speaker),
    ] {
        let mut real: Vec<_> = found.iter().map(|(p, _)| p.clone()).collect();
        real.retain(|p| p.is_input == is_input);
        for p in &mut real {
            p.chosen = choice.as_ref() == Some(&p.id);
        }
        if !real.is_empty() {
            list.push(AudioPort {
                id: id.into(),
                name: "Automatic".into(),
                is_input,
                bluetooth: false,
                chosen: !real.iter().any(|p| p.chosen),
            });
        }
        list.append(&mut real);
    }
    Ports {
        list,
        numbers,
        ..Default::default()
    }
}

impl Ports {
    /// The same ports after the user chose.
    pub fn choose_again(&self, choice: &Choice) -> Self {
        let number = |id: &str| self.numbers.iter().find(|(known, _)| known == id);
        let found = self.list.iter().filter_map(|p| {
            let (_, n) = number(&p.id)?;
            Some((p.clone(), *n))
        });
        on_phone(found.collect(), choice)
    }

    fn chosen(&self, is_input: bool) -> Option<&AudioPort> {
        let mut list = self.list.iter();
        list.find(|p| p.is_input == is_input && p.chosen)
    }

    /// The chosen port in the words of `device::capture` and `device::play`.
    fn open_as(&self, is_input: bool) -> Option<String> {
        let id = &self.chosen(is_input)?.id;
        if id == AUTO_MIC || id == AUTO_SPEAKER {
            return None;
        }
        let number = self.numbers.iter().find(|(known, _)| known == id);
        Some(number.map_or(id.clone(), |(_, n)| format!("aaudio:{n}")))
    }

    pub fn mic(&self) -> Option<String> {
        self.open_as(true)
    }

    pub fn speaker(&self) -> Option<String> {
        self.open_as(false)
    }

    /// Android must be told to turn on the microphone of a Bluetooth headset. Until then, and
    /// while it is on, the headset plays like in a phone call.
    pub fn bluetooth_mic(&self) -> bool {
        self.chosen(true).is_some_and(|p| p.bluetooth)
    }

    /// Whether sound for "Automatic" or for a headset goes the way of phone calls.
    pub fn plays_like_a_call(&self) -> bool {
        self.bluetooth_mic()
            && self
                .chosen(false)
                .is_none_or(|p| p.bluetooth || p.id == AUTO_SPEAKER)
    }
}

/// Remember the choice of this port.
pub fn choose(choice: &mut Choice, port: &AudioPort) {
    let automatic = port.id == AUTO_MIC || port.id == AUTO_SPEAKER;
    let id = (!automatic).then(|| port.id.clone());
    if port.is_input {
        choice.mic = id;
    } else {
        choice.speaker = id;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(id: &str, is_input: bool) -> AudioPort {
        AudioPort {
            id: id.into(),
            name: id.into(),
            is_input,
            bluetooth: id.starts_with("bt"),
            chosen: false,
        }
    }

    fn chosen(ports: &Ports) -> Vec<&str> {
        let list = ports.list.iter().filter(|p| p.chosen);
        list.map(|p| p.id.as_str()).collect()
    }

    #[test]
    fn a_pc_never_offers_the_cable_and_never_records_from_it() {
        let all = || {
            vec![
                port("Realtek", false),
                port("CABLE Input", false),
                port("CABLE Output", true),
                port("Webcam", true),
                port("Desk mic", true),
            ]
        };
        let (cable, speaker) = (Some("CABLE Output".into()), Some("Realtek".into()));
        let ports = sort_out(all(), &Choice::default(), cable.clone(), speaker);
        assert_eq!(chosen(&ports), ["Realtek", "Webcam"]);
        assert_eq!(ports.list.len(), 3);
        assert_eq!(ports.cable_out, cable);
        assert!(ports.has_cable && !ports.plays_into_cable);

        let wish = Choice {
            mic: Some("Desk mic".into()),
            speaker: None,
        };
        let ports = sort_out(all(), &wish, cable, Some("CABLE Input".into()));
        assert_eq!(chosen(&ports), ["Desk mic"]);
        assert!(ports.plays_into_cable);
        assert_eq!(ports.cable_name, "CABLE Output");

        // it is found by each of its names
        for (name, short) in [
            (full(OUR_NAME), "SoundSetu"),
            (full(("My mic", CABLE_MAKER)), "My mic"),
        ] {
            let ports = sort_out(vec![port(&name, true)], &wish, None, None);
            assert_eq!((ports.cable_out, ports.list.len()), (Some(name), 0));
            assert_eq!(ports.cable_name, short);
        }
    }

    #[test]
    fn the_cable_gets_a_new_name_only_if_the_user_gave_it_none() {
        let original = full(ORIGINAL_NAME);
        assert_eq!(new_name(&original, OUR_NAME), Some(OUR_NAME));
        assert_eq!(new_name(&full(OUR_NAME), OUR_NAME), None);
        assert_eq!(
            new_name(&full(OUR_NAME), ORIGINAL_NAME),
            Some(ORIGINAL_NAME)
        );
        assert_eq!(new_name(&original, ORIGINAL_NAME), None);
        let by_user = "My mic (VB-Audio Virtual Cable)";
        assert_eq!(new_name(by_user, OUR_NAME), None);
        assert_eq!(new_name(by_user, ORIGINAL_NAME), None);
    }

    #[test]
    fn a_phone_goes_back_to_automatic_while_the_headset_is_away() {
        let phone = [(port("bottom", true), 20), (port("speaker", false), 3)];
        let headset = [(port("bt-mic", true), 40), (port("bt-ear", false), 41)];
        let mut choice = Choice::default();
        choose(&mut choice, &headset[0].0);

        let without = on_phone(phone.to_vec(), &choice);
        assert_eq!(chosen(&without), [AUTO_MIC, AUTO_SPEAKER]);
        assert_eq!((without.mic(), without.bluetooth_mic()), (None, false));

        let with = on_phone([phone.clone(), headset].concat(), &choice);
        assert_eq!(chosen(&with), ["bt-mic", AUTO_SPEAKER]);
        assert_eq!(with.mic().as_deref(), Some("aaudio:40"));
        assert!(with.plays_like_a_call());

        // the phone's own speaker stays what it is
        choose(&mut choice, &phone[1].0);
        let with = on_phone(phone.to_vec(), &choice);
        assert_eq!(with.speaker().as_deref(), Some("aaudio:3"));
        assert!(!with.plays_like_a_call());

        choose(&mut choice, &with.list[0]);
        assert_eq!(choice.mic, None);
    }
}
