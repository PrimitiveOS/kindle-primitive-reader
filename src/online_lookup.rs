//! User-requested Wikipedia and translation lookups. The worker has no book or library path.
use std::io::{self, Read, Write};
use std::ops::Range;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use url::Url;

mod media;
pub(crate) use media::{ImageJob, MAX_PICTURES, Picture, Request as ImageRequest};

pub(crate) const MAX_TEXT_BYTES: usize = 6000;
const MAX_RESPONSE: u64 = 384 * 1024;
const MAX_RESULT: usize = 96 * 1024;
const MAX_LANGUAGE_LINKS: usize = 500;
const JOB_LIMIT: Duration = Duration::from_secs(45);
const USER_AGENT: &str = concat!(
    "PrimitiveOS-Reader/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/PrimitiveOS/kindle-primitive-reader)"
);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) enum Service {
    #[default]
    Wikipedia,
    Google,
    MyMemory,
}

impl Service {
    pub fn name(self) -> &'static str {
        match self {
            Self::Wikipedia => "Wikipedia",
            Self::Google => "Google Translate",
            Self::MyMemory => "MyMemory",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct Request {
    pub service: Service,
    pub text: String,
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub full_article: bool,
    #[serde(default)]
    pub with_romanization: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Article {
    pub title: String,
    pub text: String,
    #[serde(default)]
    pub languages: Vec<LanguageLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub romanization: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<media::Link>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct LanguageLink {
    pub code: String,
    pub name: Option<String>,
    pub title: String,
}

impl Article {
    pub(crate) fn display_text(&self) -> String {
        match (&self.source, &self.romanization) {
            (Some(source), Some(romanization)) => format!(
                "Source:\n{source}\n\nRomanization:\n{romanization}\n\nTranslation:\n{}",
                self.text
            ),
            (Some(source), None) => {
                format!("Source:\n{source}\n\nTranslation:\n{}", self.text)
            }
            (None, _) => self.text.clone(),
        }
    }
}

pub(crate) fn language(code: &str) -> bool {
    let mut parts = code.split('-');
    let first = parts.next().unwrap_or("");
    (2..=3).contains(&first.len())
        && first.bytes().all(|c| c.is_ascii_lowercase())
        && parts.all(|p| (2..=8).contains(&p.len()) && p.bytes().all(|c| c.is_ascii_alphanumeric()))
        && code.len() <= 24
}

impl Request {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.text.trim().is_empty() {
            return Err("Enter a word or select readable text.".into());
        }
        if self.text.len() > MAX_TEXT_BYTES {
            return Err("This page is too long. Select a shorter passage.".into());
        }
        if !language(&self.to) {
            return Err("Enter a target language code, such as en or vi.".into());
        }
        if self.service == Service::Wikipedia {
            if self.full_article && self.text.len() > 256 {
                return Err("This Wikipedia article title is too long.".into());
            }
            if !self.full_article && self.text.chars().count() > 150 {
                return Err("Choose a shorter Wikipedia search term.".into());
            }
        } else {
            if self.full_article {
                return Err("Choose a Wikipedia article first.".into());
            }
            if !(language(&self.from) || (self.service == Service::Google && self.from == "auto")) {
                return Err("Choose the source language before using this provider.".into());
            }
            if self.from == self.to {
                return Err("Choose two different translation languages.".into());
            }
        }
        Ok(())
    }
}

fn translation_chunks(text: &str, limit: usize) -> Vec<Range<usize>> {
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let mut end = text.floor_char_boundary((start + limit).min(text.len()));
        if end < text.len() {
            if let Some((i, c)) = text[start..end]
                .char_indices()
                .rfind(|(_, c)| c.is_whitespace())
            {
                end = start + i + c.len_utf8();
            }
        }
        chunks.push(start..end);
        start = end;
    }
    chunks
}

fn wiki_api(lang: &str) -> Url {
    Url::parse(&format!(
        "https://{}.wikipedia.org/w/api.php",
        lang.to_ascii_lowercase()
    ))
    .expect("validated Wikipedia language")
}

fn endpoint(request: &Request, text: &str) -> Url {
    let mut url = match request.service {
        Service::Wikipedia => wiki_api(&request.to),
        Service::Google => {
            Url::parse("https://translate.googleapis.com/translate_a/single").unwrap()
        }
        Service::MyMemory => Url::parse("https://api.mymemory.translated.net/get").unwrap(),
    };
    let mut params = url.query_pairs_mut();
    match request.service {
        Service::Wikipedia => {
            params.extend_pairs([
                ("action", "query"),
                ("format", "json"),
                ("formatversion", "2"),
                ("prop", "extracts|langlinks"),
                ("explaintext", "1"),
                ("redirects", "1"),
                ("llprop", "autonym|langname"),
            ]);
            if request.full_article {
                params.append_pair("lllimit", "500");
                params.append_pair("titles", text);
            } else {
                params.extend_pairs([
                    ("lllimit", "10"),
                    ("generator", "search"),
                    ("gsrsearch", text),
                    ("gsrnamespace", "0"),
                    ("gsrlimit", "3"),
                    ("exintro", "1"),
                    ("exlimit", "3"),
                ]);
            }
        }
        Service::Google => {
            params.extend_pairs([
                ("client", "gtx"),
                ("sl", &request.from),
                ("tl", &request.to),
                ("dt", "t"),
                ("q", text),
            ]);
            if request.with_romanization {
                params.append_pair("dt", "rm");
            }
        }
        Service::MyMemory => {
            params
                .append_pair("langpair", &format!("{}|{}", request.from, request.to))
                .append_pair("q", text);
        }
    }
    drop(params);
    url
}

fn wiki_images_endpoint(mut url: Url, full_article: bool) -> Url {
    let params: Vec<_> = url
        .query_pairs()
        .map(|(key, value)| {
            let value = if key == "prop" {
                "extracts|langlinks|pageimages".into()
            } else {
                value.into_owned()
            };
            (key.into_owned(), value)
        })
        .collect();
    url.query_pairs_mut()
        .clear()
        .extend_pairs(params)
        .extend_pairs([
            ("piprop", "thumbnail|name"),
            ("pithumbsize", if full_article { "500" } else { "250" }),
            ("pilimit", "3"),
        ]);
    url
}

fn wikipedia(json: &Value) -> Result<Vec<Article>, String> {
    if let Some(code) = json.pointer("/error/code").and_then(Value::as_str) {
        return Err(match code {
            "maxlag" | "ratelimited" => "Wikipedia is busy. Try again later.",
            _ => "Wikipedia could not complete the search.",
        }
        .into());
    }
    let mut pages: Vec<_> = json
        .pointer("/query/pages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    pages.sort_by_key(|p| p["index"].as_u64().unwrap_or(0));
    let mut articles = Vec::new();
    for page in pages.into_iter().take(3) {
        if let (Some(title), Some(text)) = (page["title"].as_str(), page["extract"].as_str())
            && !text.trim().is_empty()
        {
            articles.push(Article {
                title: title.to_owned(),
                text: text.to_owned(),
                languages: language_links(&page["langlinks"]),
                source: None,
                romanization: None,
                thumbnail: media::thumbnail(page),
            });
        }
    }
    if articles.is_empty() {
        return Err("Wikipedia has no article for this search in that language.".into());
    }
    Ok(articles)
}

fn language_links(value: &Value) -> Vec<LanguageLink> {
    let mut links: Vec<_> = value
        .as_array()
        .into_iter()
        .flatten()
        .take(MAX_LANGUAGE_LINKS)
        .filter_map(|link| {
            let code = link["lang"].as_str()?.trim().to_ascii_lowercase();
            let title = link["title"].as_str()?.trim();
            if !language(&code)
                || title.is_empty()
                || title.len() > 256
                || title.chars().any(char::is_control)
            {
                return None;
            }
            let name = link["langname"]
                .as_str()
                .or_else(|| link["autonym"].as_str())
                .map(str::trim)
                .filter(|name| {
                    !name.is_empty() && name.len() <= 64 && !name.chars().any(char::is_control)
                })
                .map(str::to_owned);
            Some(LanguageLink {
                code,
                name,
                title: title.to_owned(),
            })
        })
        .collect();
    links.sort_by(|left, right| {
        left.code
            .cmp(&right.code)
            .then(left.title.cmp(&right.title))
    });
    links.dedup_by(|left, right| left.code == right.code);
    links.truncate(MAX_LANGUAGE_LINKS);
    links
}

struct Translation {
    text: String,
    source: Option<String>,
    romanization: Option<String>,
}

fn translation(
    json: &Value,
    service: Service,
    with_romanization: bool,
) -> Result<Translation, String> {
    let (text, source, romanization) = if service == Service::Google {
        let segments = json.pointer("/0").and_then(Value::as_array);
        let segments = segments.into_iter().flatten().collect::<Vec<_>>();
        let text = segments
            .iter()
            .filter_map(|segment| segment.get(0)?.as_str())
            .collect::<String>();
        let source = with_romanization.then(|| {
            segments
                .iter()
                .filter_map(|segment| segment.get(1)?.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        });
        let romanization = with_romanization.then(|| {
            segments
                .iter()
                .filter_map(|segment| segment.get(3)?.as_str())
                .filter(|part| !part.trim().is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        });
        (
            text,
            source.filter(|value| !value.is_empty()),
            romanization.filter(|value| !value.is_empty()),
        )
    } else {
        if json["quotaFinished"].as_bool() == Some(true)
            || json["responseStatus"].as_u64() == Some(429)
        {
            return Err("MyMemory's translation quota is in use. Try later.".into());
        }
        let status = &json["responseStatus"];
        if status.as_u64() != Some(200) && status.as_str() != Some("200") {
            return Err("MyMemory could not translate this language pair.".into());
        }
        (
            json.pointer("/responseData/translatedText")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            None,
            None,
        )
    };
    if text.trim().is_empty() {
        return Err(format!("{} returned no translation.", service.name()));
    }
    Ok(Translation {
        text,
        source,
        romanization,
    })
}

#[cfg(test)]
fn resolve(
    request: &Request,
    mut fetch: impl FnMut(Url) -> Result<Value, String>,
) -> Result<Vec<Article>, String> {
    resolve_with_images(request, false, &mut fetch)
}

fn resolve_with_images(
    request: &Request,
    thumbnails: bool,
    mut fetch: impl FnMut(Url) -> Result<Value, String>,
) -> Result<Vec<Article>, String> {
    request.validate()?;
    let articles = match request.service {
        Service::Wikipedia => {
            let text = endpoint(request, &request.text);
            if thumbnails {
                fetch(wiki_images_endpoint(text.clone(), request.full_article))
                    .and_then(|json| wikipedia(&json))
                    .or_else(|_| wikipedia(&fetch(text)?))?
            } else {
                let mut articles = wikipedia(&fetch(text)?)?;
                for article in &mut articles {
                    article.thumbnail = None;
                }
                articles
            }
        }
        service => {
            let limit = if service == Service::MyMemory {
                500
            } else {
                1400
            };
            let mut result = String::new();
            let mut sources = Vec::new();
            let mut romanized = Vec::new();
            for range in translation_chunks(&request.text, limit) {
                let chunk = &request.text[range];
                let content = chunk.trim();
                if content.is_empty() {
                    result.push_str(chunk);
                    continue;
                }
                let received = translation(
                    &fetch(endpoint(request, content))?,
                    service,
                    request.with_romanization,
                )?;
                if let Some(part) = received.source {
                    sources.push(part);
                }
                if let Some(part) = received.romanization {
                    romanized.push(part);
                }
                let prefix = chunk.len() - chunk.trim_start().len();
                let end = chunk.trim_end().len();
                result.push_str(&chunk[..prefix]);
                result.push_str(received.text.trim());
                result.push_str(&chunk[end..]);
                if result.len() > MAX_RESULT {
                    return Err("The translation exceeds the display limit.".into());
                }
            }
            vec![Article {
                title: "Translation".into(),
                text: result,
                languages: Vec::new(),
                source: (service == Service::Google && request.with_romanization).then(|| {
                    if sources.is_empty() {
                        request.text.clone()
                    } else {
                        sources.join(" ")
                    }
                }),
                romanization: (!romanized.is_empty()).then(|| romanized.join(" ")),
                thumbnail: None,
            }]
        }
    };
    if articles
        .iter()
        .map(|a| a.title.len() + a.text.len())
        .sum::<usize>()
        > MAX_RESULT
    {
        return Err(
            "The article is too long for this reader. Open its introduction instead.".into(),
        );
    }
    Ok(articles)
}

fn live_fetch(url: Url, agent: &ureq::Agent) -> Result<Value, String> {
    let mut response = agent.get(url.as_str()).call().map_err(|_| {
        "Could not reach the provider over HTTPS. Check Wi-Fi and the device clock.".to_owned()
    })?;
    match response.status().as_u16() {
        200 => (),
        429 => return Err("The provider is rate limiting requests. Try later or choose another translation provider.".into()),
        other => return Err(format!("The provider returned HTTP {other}.")),
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE)
        .read_to_vec()
        .map_err(|_| "The provider response is too large or incomplete.".to_owned())?;
    serde_json::from_slice(&bytes)
        .map_err(|_| "The provider returned an unreadable response.".into())
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .http_status_as_error(false)
            .user_agent(USER_AGENT)
            .timeout_global(Some(timeout))
            .build(),
    )
}

#[derive(Serialize, Deserialize)]
struct WorkerRequest {
    #[serde(flatten)]
    lookup: Request,
    #[serde(default)]
    thumbnails: bool,
}

/// Worker protocol on stdin/stdout keeps user text out of process arguments and diagnostic logs.
pub fn worker() -> crate::Result<()> {
    let request: WorkerRequest =
        serde_json::from_reader(io::stdin().lock().take(MAX_TEXT_BYTES as u64 * 6 + 512))?;
    let agent = agent(Duration::from_secs(15));
    let reply = resolve_with_images(&request.lookup, request.thumbnails, |url| {
        live_fetch(url, &agent)
    });
    serde_json::to_writer(io::stdout().lock(), &reply)?;
    Ok(())
}

pub fn image_worker() -> crate::Result<()> {
    media::worker()
}

pub(crate) struct Job<T = Vec<Article>> {
    child: Child,
    receiver: Receiver<Result<T, String>>,
    pub poll_at: Instant,
    end: Instant,
}

impl Job {
    pub fn start(request: &Request, thumbnails: bool) -> crate::Result<Self> {
        let mut command = Command::new(std::env::current_exe()?);
        command.arg("--lookup-worker");
        Self::spawn_text(command, request, thumbnails)
    }

    #[cfg(test)]
    pub(crate) fn spawn(command: Command, request: &Request) -> crate::Result<Self> {
        Self::spawn_text(command, request, false)
    }

    fn spawn_text(command: Command, request: &Request, thumbnails: bool) -> crate::Result<Self> {
        request.validate()?;
        let payload = serde_json::to_vec(&WorkerRequest {
            lookup: request.clone(),
            thumbnails,
        })?;
        Self::spawn_payload(command, payload, MAX_RESULT as u64 * 6 + 12_288, JOB_LIMIT)
    }
}

impl<T: DeserializeOwned + Send + 'static> Job<T> {
    fn spawn_payload(
        mut command: Command,
        payload: Vec<u8>,
        response_limit: u64,
        time_limit: Duration,
    ) -> crate::Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut input = child.stdin.take().expect("piped stdin");
        let output = child.stdout.take().expect("piped stdout");
        let (sender, receiver) = mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("lookup-result".into())
            .spawn(move || {
                let reply = (|| {
                    input.write_all(&payload)?;
                    drop(input);
                    serde_json::from_reader(output.take(response_limit)).map_err(io::Error::other)
                })()
                .unwrap_or_else(|_| Err("The online lookup ended before a result arrived.".into()));
                let _ = sender.send(reply);
            });
        if let Err(error) = thread {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.into());
        }
        let now = Instant::now();
        Ok(Self {
            child,
            receiver,
            poll_at: now + Duration::from_millis(120),
            end: now + time_limit,
        })
    }

    pub fn poll(&mut self, now: Instant) -> Option<Result<T, String>> {
        self.poll_at = now + Duration::from_millis(120);
        match self.receiver.try_recv() {
            Ok(value) => Some(value),
            Err(TryRecvError::Disconnected) => Some(Err("The lookup worker stopped.".into())),
            Err(TryRecvError::Empty) if now >= self.end => {
                Some(Err("The online lookup timed out.".into()))
            }
            Err(TryRecvError::Empty) => None,
        }
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wikipedia_language_links_are_validated_sorted_deduplicated_and_bounded() {
        let pages = wikipedia(&json!({
            "query": {"pages": [{
                "title": "Harbor",
                "extract": "A sheltered place for boats.",
                "langlinks": [
                    {"lang":"vi", "title":"Cảng", "langname":"Vietnamese"},
                    {"lang":"fr", "title":"Port", "autonym":"Français"},
                    {"lang":"fr", "title":"Port maritime", "langname":"French"},
                    {"lang":"bad/host", "title":"https://example.invalid"},
                    {"lang":"de", "title":"Steg\nInjected"}
                ]
            }]}
        }))
        .unwrap();
        assert_eq!(
            pages[0].languages,
            vec![
                LanguageLink {
                    code: "fr".into(),
                    name: Some("Français".into()),
                    title: "Port".into(),
                },
                LanguageLink {
                    code: "vi".into(),
                    name: Some("Vietnamese".into()),
                    title: "Cảng".into(),
                },
            ]
        );

        let oversized = Value::Array(
            (0..MAX_LANGUAGE_LINKS + 5)
                .map(|index| {
                    let high = char::from(b'a' + ((index / 26) % 26) as u8);
                    let low = char::from(b'a' + (index % 26) as u8);
                    json!({
                        "lang": format!("x{high}{low}"),
                        "title": format!("Page {index}")
                    })
                })
                .collect(),
        );
        assert_eq!(language_links(&oversized).len(), MAX_LANGUAGE_LINKS);
    }

    #[test]
    fn wikipedia_media_query_keeps_text_first_and_recovers_from_a_pageimage_error() {
        let request = request(Service::Wikipedia, "Port & shore");
        let mut visited = Vec::new();
        let pages = resolve_with_images(&request, true, |url| {
            let params: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
            let prop = &params["prop"];
            visited.push(prop.clone());
            assert_eq!(params["gsrsearch"], "Port & shore");
            assert_eq!(params["lllimit"], "10");
            assert_eq!(params["llprop"], "autonym|langname");
            if prop == "extracts|langlinks|pageimages" {
                assert_eq!(params["pithumbsize"], "250");
                Ok(json!({"error":{"code":"unknown_prop"}}))
            } else {
                assert!(!params.contains_key("pithumbsize"));
                Ok(json!({"query":{"pages":[{"title":"Port","extract":"Readable text."}]}}))
            }
        })
        .unwrap();
        assert_eq!(
            visited,
            ["extracts|langlinks|pageimages", "extracts|langlinks"]
        );
        assert_eq!(pages[0].text, "Readable text.");
        assert!(pages[0].thumbnail.is_none());

        let pages = resolve_with_images(&request, false, |url| {
            assert_eq!(url.query_pairs().find(|(key,_)| key == "prop").unwrap().1, "extracts|langlinks");
            Ok(json!({"query":{"pages":[{
                "title":"Port","extract":"Readable text.",
                "pageimage":"Harbor.png",
                "thumbnail":{"source":"https://upload.wikimedia.org/wikipedia/commons/a/ab/Harbor.png"}
            }]}}))
        }).unwrap();
        assert!(pages[0].thumbnail.is_none());
    }

    fn request(service: Service, text: &str) -> Request {
        Request {
            service,
            text: text.into(),
            from: "en".into(),
            to: "vi".into(),
            full_article: false,
            with_romanization: false,
        }
    }

    #[test]
    fn wikipedia_encodes_the_exact_query_and_fetches_full_articles_by_title() {
        let mut r = request(Service::Wikipedia, "Rock & roll + C#");
        let response = json!({"query":{"pages":[{"title":"Second","index":2,"extract":"Two."},{"title":"First","index":1,"extract":"One."}]}});
        let articles = resolve(&r, |url| {
            assert_eq!(url.host_str(), Some("vi.wikipedia.org"));
            assert!(
                url.query_pairs()
                    .any(|(k, v)| k == "gsrsearch" && v == r.text.as_str())
            );
            Ok(response.clone())
        })
        .unwrap();
        assert_eq!(articles[0].title, "First");
        r.full_article = true;
        let url = endpoint(&r, "First");
        assert!(
            url.query_pairs()
                .any(|(k, v)| k == "titles" && v == "First")
        );
        assert!(url.query_pairs().any(|(k, v)| k == "lllimit" && v == "500"));
        assert!(!url.query_pairs().any(|(k, _)| k == "exintro"));
        let mut long_title = request(Service::Wikipedia, &"A".repeat(151));
        long_title.full_article = true;
        assert!(long_title.validate().is_ok());
        long_title.text = "A".repeat(257);
        assert!(long_title.validate().is_err());
        r.to = "en.wikipedia.org.example".into();
        assert!(resolve(&r, |_| panic!("invalid host must not be contacted")).is_err());
        assert!(wikipedia(&json!({"query":{"pages":[]}})).is_err());
    }

    #[test]
    fn translation_preserves_unicode_and_chunk_boundaries_and_never_switches_providers() {
        let text = format!(
            "Hello, reader.\n{} {}",
            "眠".repeat(220),
            "bến sông".repeat(60)
        );
        let r = request(Service::MyMemory, &text);
        let mut calls = 0;
        let result = resolve(&r, |url| {
            calls += 1;
            assert_eq!(url.host_str(), Some("api.mymemory.translated.net"));
            let q = url
                .query_pairs()
                .find(|(k, _)| k == "q")
                .unwrap()
                .1
                .into_owned();
            assert!(q.len() <= 500);
            Ok(json!({"responseStatus":200,"responseData":{"translatedText":q}}))
        })
        .unwrap();
        assert!(calls > 1);
        assert_eq!(result[0].text, text);
        let r = request(Service::Google, "Two sentences.");
        assert_eq!(
            resolve(&r, |_| Ok(json!([[["Deux ", null], ["phrases.", null]]]))).unwrap()[0].text,
            "Deux phrases."
        );
        let failure = resolve(&r, |url| {
            assert_eq!(url.host_str(), Some("translate.googleapis.com"));
            Err("Rate limited".into())
        })
        .unwrap_err();
        assert_eq!(failure, "Rate limited");
        let mut invalid = request(Service::MyMemory, "A");
        invalid.from = "auto".into();
        assert!(resolve(&invalid, |_| panic!("needs source language")).is_err());
    }

    #[test]
    fn google_romanization_is_opt_in_and_keeps_the_source_and_translation() {
        let mut r = request(Service::Google, "你好");
        let plain = resolve(&r, |url| {
            assert!(
                !url.query_pairs()
                    .any(|(key, value)| key == "dt" && value == "rm")
            );
            Ok(json!([[["Hello", "你好", null, "nǐ hǎo"]]]))
        })
        .unwrap();
        assert_eq!(plain[0].text, "Hello");
        assert_eq!(plain[0].source, None);
        assert_eq!(plain[0].romanization, None);

        r.with_romanization = true;
        let result = resolve(&r, |url| {
            assert!(
                url.query_pairs()
                    .any(|(key, value)| key == "dt" && value == "rm")
            );
            Ok(json!([[["Hello", "你好!", null, "nǐ hǎo"]]]))
        })
        .unwrap();
        assert_eq!(result[0].text, "Hello");
        assert_eq!(result[0].source.as_deref(), Some("你好!"));
        assert_eq!(result[0].romanization.as_deref(), Some("nǐ hǎo"));
        assert_eq!(
            result[0].display_text(),
            "Source:\n你好!\n\nRomanization:\nnǐ hǎo\n\nTranslation:\nHello"
        );

        let mut memory = request(Service::MyMemory, "hello");
        memory.with_romanization = true;
        let result = resolve(&memory, |url| {
            assert!(!url.query_pairs().any(|(key, _)| key == "dt"));
            Ok(json!({"responseStatus":200,"responseData":{"translatedText":"xin chào"}}))
        })
        .unwrap();
        assert_eq!(result[0].text, "xin chào");
        assert!(result[0].source.is_none());
        assert!(result[0].romanization.is_none());
    }

    #[test]
    fn old_translation_requests_without_romanization_stay_valid() {
        let r: Request = serde_json::from_value(json!({
            "service":"Google",
            "text":"hello",
            "from":"en",
            "to":"vi",
            "full_article":false
        }))
        .unwrap();
        assert!(!r.with_romanization);
    }

    #[test]
    fn cancelling_reaps_the_lookup_process_and_the_ui_can_timeout() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "exec sleep 30"]);
        let mut job = Job::spawn(cmd, &request(Service::Wikipedia, "Reader")).unwrap();
        let start = Instant::now();
        assert!(job.poll(start).is_none());
        assert!(
            job.poll(start + JOB_LIMIT + Duration::from_secs(1))
                .unwrap()
                .is_err()
        );
        drop(job);
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
