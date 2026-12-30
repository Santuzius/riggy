//! Which streams of PipeWire belong to other programs, and how loud they are.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Map, Value};

/// How long the volume of a new stream may still be set by others, which ends the second one.
const SETTLING: Duration = Duration::from_millis(500);

/// Something in PipeWire as `pw-dump` describes it: whole when it is new or has changed, without `info` when it is gone.
#[derive(Debug, Deserialize)]
pub struct Object {
    id: u32,
    #[serde(rename = "type", default)]
    kind: String,
    info: Option<Info>,
}

#[derive(Debug, Deserialize)]
struct Info {
    #[serde(default)]
    props: Option<Map<String, Value>>,
    #[serde(default)]
    params: Params,
}

#[derive(Debug, Default, Deserialize)]
struct Params {
    #[serde(rename = "Props", default)]
    props: Vec<Volumes>,
}

/// The usual volume, one per channel, that the user sees and changes.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
struct Volumes {
    #[serde(rename = "channelVolumes", default)]
    channels: Vec<f32>,
    #[serde(default)]
    mute: bool,
}

/// The connection of a program to PipeWire. Browsers have one for the microphone and others for what they play.
#[derive(Debug)]
struct Client {
    is_own: bool,
    program: Option<Program>,
    /// It has used the microphone. Some programs let go of it while the user is muted, so this stays.
    has_listened: bool,
}

/// The number of its process and its file. In a sandbox the number alone may be that of another program.
#[derive(Clone, Debug, PartialEq)]
struct Program(u32, String);

#[derive(Debug)]
struct Stream {
    client: Option<u32>,
    volumes: Volumes,
    is_call: bool,
    since: Instant,
    /// The usual volume has been changed, which ends the second one, or the second one has to be another.
    is_new: bool,
}

/// The streams of other programs.
pub struct Streams {
    /// The process of the Riggy that speaks.
    own: u32,
    /// By their numbers in PipeWire, like the streams.
    clients: HashMap<u32, Client>,
    streams: HashMap<u32, Stream>,
    /// Calls get quieter, too.
    with_calls: bool,
}

impl Streams {
    pub fn new(own: u32) -> Self {
        Self {
            own,
            clients: HashMap::new(),
            streams: HashMap::new(),
            with_calls: false,
        }
    }

    pub fn learn(&mut self, objects: Vec<Object>, now: Instant) {
        // A program comes before its streams, but not always in the same list.
        for object in &objects {
            self.learn_client(object);
        }
        for Object { id, info, .. } in objects {
            let Some(info) = info else {
                self.streams.remove(&id);
                continue;
            };
            let props = info.props.unwrap_or_default();
            let client = number(&props, "client.id");
            if is_microphone(&props)
                && let Some(client) = client.and_then(|client| self.clients.get_mut(&client))
            {
                client.has_listened = true;
            }
            let mut volumes = info.params.props.into_iter();
            let volumes = volumes.find(|volumes| !volumes.channels.is_empty());
            let Some(volumes) = volumes.filter(|_| self.is_others(&props)) else {
                self.streams.remove(&id);
                continue;
            };
            let known = self.streams.get(&id);
            if known.is_none_or(|known| known.volumes != volumes) {
                let stream = Stream {
                    client,
                    volumes,
                    is_call: known.is_some_and(|known| known.is_call) || has_role_of_call(&props),
                    since: known.map_or(now, |known| known.since),
                    is_new: true,
                };
                self.streams.insert(id, stream);
            }
        }
        self.find_calls();
    }

    fn learn_client(&mut self, Object { id, kind, info }: &Object) {
        let props = info.as_ref().and_then(|info| info.props.as_ref());
        let Some(props) = props.filter(|_| kind == "PipeWire:Interface:Client") else {
            // PipeWire gives the numbers of what is gone to others.
            self.clients.remove(id);
            return;
        };
        let file = props
            .get("application.process.binary")
            .and_then(Value::as_str);
        let program = number(props, "application.process.id")
            .map(|process| Program(process, file.unwrap_or_default().into()));
        let known = self.clients.get(id);
        let client = Client {
            is_own: self.is_own(props),
            program,
            has_listened: known.is_some_and(|known| known.has_listened),
        };
        self.clients.insert(*id, client);
    }

    /// The user is in a call with what plays something and has also used the microphone.
    fn find_calls(&mut self) {
        let listeners: Vec<_> = self
            .clients
            .values()
            .filter(|client| client.has_listened)
            .filter_map(|client| client.program.as_ref())
            .collect();
        for stream in self.streams.values_mut().filter(|stream| !stream.is_call) {
            let client = stream.client.and_then(|client| self.clients.get(&client));
            let program = client.and_then(|client| client.program.as_ref());
            if program.is_some_and(|program| listeners.contains(&program)) {
                stream.is_call = true;
                stream.is_new = true;
            }
        }
    }

    pub fn include_calls(&mut self, with_calls: bool) {
        if self.with_calls != with_calls {
            self.with_calls = with_calls;
            for stream in self.streams.values_mut() {
                stream.is_new |= stream.is_call;
            }
        }
    }

    fn is_own(&self, props: &Map<String, Value>) -> bool {
        // Behind the server for PulseAudio's programs only the first one names the program itself.
        ["application.process.id", "pipewire.sec.pid"]
            .iter()
            .any(|key| number(props, key) == Some(self.own))
    }

    /// Whether a program plays something here. Filters and virtual outputs only pass on what others play, Riggy's voice too.
    fn is_others(&self, props: &Map<String, Value>) -> bool {
        let is_played = props.get("media.class").and_then(Value::as_str);
        let client = number(props, "client.id");
        is_played == Some("Stream/Output/Audio")
            && !props.contains_key("node.link-group")
            && !self.is_own(props)
            && !client
                .and_then(|client| self.clients.get(&client))
                .is_some_and(|client| client.is_own)
    }

    /// Whether a stream does not have its second volume yet, or may lose it again.
    pub fn need_volumes(&self, now: Instant) -> bool {
        let is_settling = |stream: &Stream| now < stream.since + SETTLING;
        self.streams
            .values()
            .any(|stream| stream.is_new || is_settling(stream))
    }

    /// What tells `pw-cli` to make everything quieter by this share of its volume; with 0 it is as loud as the user has set it, like calls that are left alone.
    pub fn dimmed(&mut self, strength: f32) -> String {
        let mut lines = String::new();
        for (id, stream) in &mut self.streams {
            stream.is_new = false;
            let is_spared = stream.is_call && !self.with_calls;
            let factor = factor(if is_spared { 0.0 } else { strength });
            let Volumes { channels, mute } = &stream.volumes;
            let channels: Vec<_> = channels
                .iter()
                .map(|volume| format!("{:.6}", volume * factor))
                .collect();
            lines += &format!(
                "set-param {id} Props {{ softVolumes = [ {} ] softMute = {mute} }}\n",
                channels.join(" ")
            );
        }
        lines
    }
}

/// Whether a program listens to the user here, and not to what the computer plays, as volume meters and screen recorders do.
fn is_microphone(props: &Map<String, Value>) -> bool {
    let is_set = |key: &str| match props.get(key) {
        Some(Value::String(text)) => text == "true",
        value => value == Some(&Value::Bool(true)),
    };
    props.get("media.class").and_then(Value::as_str) == Some("Stream/Input/Audio")
        && !props.contains_key("node.link-group")
        && !is_set("stream.monitor")
        && !is_set("stream.capture.sink")
}

/// Whether a program says itself that this is a call; only few do. The second name is PulseAudio's.
fn has_role_of_call(props: &Map<String, Value>) -> bool {
    let role = props.get("media.role").and_then(Value::as_str);
    matches!(role, Some("Communication" | "phone"))
}

/// How much is left of a sound whose volume is turned down by this share. The volume that people see is the cube root of the factor.
fn factor(strength: f32) -> f32 {
    (1.0 - strength.clamp(0.0, 1.0)).powi(3)
}

/// Some programs write numbers as texts.
fn number(props: &Map<String, Value>, key: &str) -> Option<u32> {
    match props.get(key)? {
        Value::String(text) => text.parse().ok(),
        value => value.as_u64().and_then(|value| value.try_into().ok()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const RIGGY: u32 = 700;

    fn objects(list: Value) -> Vec<Object> {
        serde_json::from_value(list).unwrap()
    }

    fn stream(id: u32, client: u32, volume: f32, mute: bool) -> Value {
        json!({
            "id": id,
            "type": "PipeWire:Interface:Node",
            "info": {
                "props": { "media.class": "Stream/Output/Audio", "client.id": client },
                "params": { "Props": [
                    { "volume": 1.0, "mute": mute, "channelVolumes": [volume, volume] },
                    { "params": ["audio.channels", 2] },
                ] },
            },
        })
    }

    fn client(id: u32, process: u32, file: &str) -> Value {
        let props = json!({
            "pipewire.sec.pid": process,
            "application.process.id": process,
            "application.process.binary": file,
        });
        json!({ "id": id, "type": "PipeWire:Interface:Client", "info": { "props": props } })
    }

    fn microphone(id: u32, client: u32) -> Value {
        let props = json!({ "media.class": "Stream/Input/Audio", "client.id": client });
        json!({ "id": id, "type": "PipeWire:Interface:Node", "info": { "props": props } })
    }

    /// The streams that are quieter than the user has set them.
    fn quiet(streams: &mut Streams) -> Vec<u32> {
        let lines = streams.dimmed(1.0);
        let mut quiet: Vec<_> = lines
            .lines()
            .filter(|line| line.contains("[ 0.000000"))
            .map(|line| line.split(' ').nth(1).unwrap().parse().unwrap())
            .collect();
        quiet.sort();
        quiet
    }

    #[test]
    fn calls_stay_as_loud_as_they_are_unless_the_user_wants_it() {
        let mut streams = Streams::new(RIGGY);
        let now = Instant::now();
        let later = now + SETTLING;
        let mut marked = stream(13, 4, 1.0, false);
        marked["info"]["props"]["media.role"] = json!("Communication");
        let mut meter = microphone(14, 3);
        meter["info"]["props"]["stream.capture.sink"] = json!(true);
        let list = json!([
            // A browser listens and plays through two connections.
            client(1, 800, "browser"),
            client(2, 800, "browser"),
            client(3, 900, "player"),
            client(4, 901, "phone"),
            // The same number, but in a sandbox.
            client(5, 800, "game"),
            stream(10, 2, 1.0, false),
            stream(11, 3, 1.0, false),
            stream(12, 5, 1.0, false),
            marked,
            meter,
        ]);
        streams.learn(objects(list), now);
        assert_eq!(quiet(&mut streams), [10, 11, 12]);
        // The call begins, and then the user is muted.
        streams.learn(objects(json!([microphone(15, 1)])), later);
        assert!(streams.need_volumes(later));
        assert_eq!(quiet(&mut streams), [11, 12]);
        streams.learn(objects(json!([{ "id": 15, "info": null }])), later);
        assert_eq!(quiet(&mut streams), [11, 12]);
        streams.include_calls(true);
        assert!(streams.need_volumes(later));
        assert_eq!(quiet(&mut streams), [10, 11, 12, 13]);
    }

    #[test]
    fn only_what_other_programs_play_gets_quieter() {
        let mut streams = Streams::new(RIGGY);
        let mut passed_on = stream(12, 3, 1.0, false);
        passed_on["info"]["props"]["node.link-group"] = json!("loopback-1");
        let mut output = stream(13, 3, 1.0, false);
        output["info"]["props"]["media.class"] = json!("Audio/Sink");
        let mut through_pulse = stream(14, 3, 1.0, false);
        through_pulse["info"]["props"]["application.process.id"] = json!("700");
        let list = json!([
            stream(10, 1, 1.0, false),
            stream(11, 2, 0.5, true),
            passed_on,
            output,
            through_pulse,
            client(1, RIGGY, "riggy"),
            client(2, 800, "player"),
        ]);
        streams.learn(objects(list), Instant::now());
        assert_eq!(
            streams.dimmed(0.5),
            "set-param 11 Props { softVolumes = [ 0.062500 0.062500 ] softMute = true }\n"
        );
        streams.learn(objects(json!([{ "id": 11, "info": null }])), Instant::now());
        assert_eq!(streams.dimmed(0.5), "");
    }

    #[test]
    fn a_volume_that_the_user_changes_is_noticed() {
        let mut streams = Streams::new(RIGGY);
        let start = Instant::now();
        let later = start + SETTLING;
        streams.learn(objects(json!([stream(10, 1, 1.0, false)])), start);
        assert!(streams.need_volumes(later));
        streams.dimmed(0.5);
        assert!(streams.need_volumes(start));
        assert!(!streams.need_volumes(later));
        // PipeWire also tells what this program has changed itself.
        streams.learn(objects(json!([stream(10, 1, 1.0, false)])), later);
        assert!(!streams.need_volumes(later));
        streams.learn(objects(json!([stream(10, 1, 0.8, false)])), later);
        assert!(streams.need_volumes(later));
        assert!(streams.dimmed(0.0).contains("[ 0.800000 0.800000 ]"));
    }
}
