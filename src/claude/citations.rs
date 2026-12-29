use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Citation metadata returned alongside text content.
///
/// `citation_type` says which fields are set. Web search citations use `url`,
/// `title`, and `encrypted_index`. Document citations use `document_index`,
/// `document_title`, and a character, page, or block range. Search result
/// citations use `source`, `title`, `search_result_index`, and a block range.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Citation {
    #[serde(rename = "type")]
    pub citation_type: String,
    /// Address of a web search result. Empty for other citations.
    #[serde(deserialize_with = "null_as_default")]
    pub url: String,
    /// Title of a web search result or search result. Empty when there is none.
    #[serde(deserialize_with = "null_as_default")]
    pub title: String,
    pub encrypted_index: Option<String>,
    pub cited_text: Option<String>,
    /// Index of the cited document among all documents in the request.
    pub document_index: Option<u32>,
    /// Title of the cited document.
    pub document_title: Option<String>,
    /// ID of the cited file.
    pub file_id: Option<String>,
    /// First cited character, counted from 0.
    pub start_char_index: Option<u32>,
    /// Character after the end of the cited text.
    pub end_char_index: Option<u32>,
    /// First cited page, counted from 1.
    pub start_page_number: Option<u32>,
    /// Page after the end of the cited text.
    pub end_page_number: Option<u32>,
    /// First cited content block, counted from 0.
    pub start_block_index: Option<u32>,
    /// Content block after the end of the cited text.
    pub end_block_index: Option<u32>,
    /// Source of a cited search result block.
    pub source: Option<String>,
    /// Index of the cited search result among those in the request.
    pub search_result_index: Option<u32>,
}

// Claude requires `title` and `document_title` when a citation is sent back,
// also when they are null, and refuses fields of other kinds of citation.
impl Serialize for Citation {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let kind = self.citation_type.as_str();
        let titled = matches!(kind, "web_search_result_location" | "search_result_location");
        let document = matches!(kind, "char_location" | "page_location" | "content_block_location");

        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("type", kind)?;
        if !self.url.is_empty() {
            map.serialize_entry("url", &self.url)?;
        }
        if titled || !self.title.is_empty() {
            map.serialize_entry("title", &non_empty(&self.title))?;
        }
        if document || self.document_title.is_some() {
            map.serialize_entry("document_title", &self.document_title)?;
        }
        for (name, text) in [
            ("encrypted_index", &self.encrypted_index),
            ("cited_text", &self.cited_text),
            ("source", &self.source),
        ] {
            if let Some(text) = text {
                map.serialize_entry(name, text)?;
            }
        }
        for (name, index) in [
            ("document_index", self.document_index),
            ("start_char_index", self.start_char_index),
            ("end_char_index", self.end_char_index),
            ("start_page_number", self.start_page_number),
            ("end_page_number", self.end_page_number),
            ("start_block_index", self.start_block_index),
            ("end_block_index", self.end_block_index),
            ("search_result_index", self.search_result_index),
        ] {
            if let Some(index) = index {
                map.serialize_entry(name, &index)?;
            }
        }
        map.end()
    }
}

fn non_empty(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

pub(super) fn null_as_default<'de, T, D>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Option::unwrap_or_default)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_kind_of_citation_can_be_sent_back() {
        for (reply, request) in [
            (
                json!({"type": "char_location", "cited_text": "The grass", "document_index": 0,
                    "document_title": null, "file_id": null, "start_char_index": 0,
                    "end_char_index": 9}),
                json!({"type": "char_location", "cited_text": "The grass", "document_index": 0,
                    "document_title": null, "start_char_index": 0, "end_char_index": 9}),
            ),
            (
                json!({"type": "page_location", "cited_text": "Water", "document_index": 1,
                    "document_title": "PDF", "start_page_number": 5, "end_page_number": 6}),
                json!({"type": "page_location", "cited_text": "Water", "document_index": 1,
                    "document_title": "PDF", "start_page_number": 5, "end_page_number": 6}),
            ),
            (
                json!({"type": "web_search_result_location", "cited_text": "Claude",
                    "encrypted_index": "abc", "title": null, "url": "https://example.com"}),
                json!({"type": "web_search_result_location", "cited_text": "Claude",
                    "encrypted_index": "abc", "title": null, "url": "https://example.com"}),
            ),
            (
                json!({"type": "search_result_location", "cited_text": "Text", "source": "kb/1",
                    "title": "Guide", "search_result_index": 0, "start_block_index": 0,
                    "end_block_index": 1}),
                json!({"type": "search_result_location", "cited_text": "Text", "source": "kb/1",
                    "title": "Guide", "search_result_index": 0, "start_block_index": 0,
                    "end_block_index": 1}),
            ),
        ] {
            let citation: Citation = serde_json::from_value(reply).unwrap();
            assert_eq!(serde_json::to_value(citation).unwrap(), request);
        }
    }
}
