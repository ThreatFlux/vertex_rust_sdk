use super::*;

#[test]
fn test_content_creation() {
    let content = Content::user_text("Hello, world!");
    assert_eq!(content.role, "user");
    assert_eq!(content.parts.len(), 1);

    if let Part::Text { text } = &content.parts[0] {
        assert_eq!(text, "Hello, world!");
    } else {
        panic!("Expected text part");
    }
}

#[test]
fn test_generation_config_default() {
    let config = GenerationConfig::default();
    assert_eq!(config.temperature, Some(0.7));
    assert_eq!(config.max_output_tokens, Some(2048));
    assert_eq!(config.response_mime_type, None);
    assert_eq!(config.response_schema, None);
}

#[test]
fn test_generation_config_structured_output() {
    let config = GenerationConfig::default()
        .with_json_response()
        .with_response_schema(GenerationConfig::person_schema());

    assert_eq!(config.response_mime_type, Some("application/json".to_string()));
    assert!(config.response_schema.is_some());
}

#[test]
fn test_person_schema() {
    let schema = GenerationConfig::person_schema();
    assert_eq!(schema["type"], "object");
    assert!(schema["properties"]["name"].is_object());
    assert!(schema["required"].is_array());
}

#[test]
fn test_part_text() {
    let part = Part::text("test");
    if let Part::Text { text } = part {
        assert_eq!(text, "test");
    } else {
        panic!("Expected text part");
    }
}

#[test]
fn test_thinking_config() {
    let auto_config = ThinkingConfig::auto();
    assert_eq!(auto_config.budget_value(), Some(-1));

    let disabled_config = ThinkingConfig::disabled();
    assert_eq!(disabled_config.budget_value(), Some(0));

    let budget_config = ThinkingConfig::with_budget(512);
    assert_eq!(budget_config.budget_value(), Some(512));

    let default_config = ThinkingConfig::default_budget();
    assert_eq!(default_config.budget_value(), Some(1024));

    let level_config = ThinkingConfig::with_level(ThinkingLevel::High);
    assert_eq!(level_config.level_value(), Some(ThinkingLevel::High));
    assert_eq!(level_config.budget_value(), None);

    // Test budget clamping.
    let large_budget = ThinkingConfig::with_budget(50_000);
    assert_eq!(large_budget.budget_value(), Some(32_768));

    let negative_budget = ThinkingConfig::with_budget(-5);
    assert_eq!(negative_budget.budget_value(), Some(0));
}

#[test]
fn test_generation_config_with_thinking() {
    let config = GenerationConfig::default().with_thinking();
    assert!(config.thinking_config.is_some());
    assert_eq!(config.thinking_config.as_ref().unwrap().budget_value(), Some(-1));

    let config_budget = GenerationConfig::default().with_thinking_budget(256);
    assert!(config_budget.thinking_config.is_some());
    assert_eq!(config_budget.thinking_config.as_ref().unwrap().budget_value(), Some(256));

    let config_disabled = GenerationConfig::default().without_thinking();
    assert!(config_disabled.thinking_config.is_some());
    assert_eq!(config_disabled.thinking_config.as_ref().unwrap().budget_value(), Some(0));

    let level_config = GenerationConfig::default().with_thinking_level(ThinkingLevel::Low);
    assert_eq!(
        level_config.thinking_config.as_ref().unwrap().level_value(),
        Some(ThinkingLevel::Low)
    );
}

#[test]
fn test_usage_metadata_full() {
    let usage = UsageMetadata {
        prompt_token_count: 100,
        candidates_token_count: Some(50),
        total_token_count: 150,
        traffic_type: Some("ON_DEMAND".to_string()),
        ..Default::default()
    };

    assert_eq!(usage.prompt_token_count, 100);
    assert_eq!(usage.candidates_token_count, Some(50));
    assert_eq!(usage.total_token_count, 150);
    assert_eq!(usage.traffic_type, Some("ON_DEMAND".to_string()));
}

#[test]
fn test_usage_metadata_minimal() {
    let usage = UsageMetadata { prompt_token_count: 0, total_token_count: 0, ..Default::default() };

    assert_eq!(usage.prompt_token_count, 0);
    assert_eq!(usage.candidates_token_count, None);
    assert_eq!(usage.total_token_count, 0);
    assert_eq!(usage.traffic_type, None);
}

#[test]
fn test_usage_metadata_deserialization_full() {
    let json = r#"{
        "promptTokenCount": 100,
        "candidatesTokenCount": 50,
        "totalTokenCount": 150,
        "trafficType": "ON_DEMAND"
    }"#;

    let usage: UsageMetadata = serde_json::from_str(json).unwrap();
    assert_eq!(usage.prompt_token_count, 100);
    assert_eq!(usage.candidates_token_count, Some(50));
    assert_eq!(usage.total_token_count, 150);
    assert_eq!(usage.traffic_type, Some("ON_DEMAND".to_string()));
}

#[test]
fn test_usage_metadata_deserialization_traffic_type_only() {
    // Test intermediate streaming chunks that only have trafficType.
    let json = r#"{
        "trafficType": "ON_DEMAND"
    }"#;

    let usage: UsageMetadata = serde_json::from_str(json).unwrap();
    assert_eq!(usage.prompt_token_count, 0); // default
    assert_eq!(usage.candidates_token_count, None);
    assert_eq!(usage.total_token_count, 0); // default
    assert_eq!(usage.traffic_type, Some("ON_DEMAND".to_string()));
}

#[test]
fn test_usage_metadata_deserialization_partial() {
    // Test final chunk with counts but no candidatesTokenCount.
    let json = r#"{
        "promptTokenCount": 10,
        "totalTokenCount": 10
    }"#;

    let usage: UsageMetadata = serde_json::from_str(json).unwrap();
    assert_eq!(usage.prompt_token_count, 10);
    assert_eq!(usage.candidates_token_count, None);
    assert_eq!(usage.total_token_count, 10);
    assert_eq!(usage.traffic_type, None);
}

#[test]
fn test_usage_metadata_serialization() {
    let usage = UsageMetadata {
        prompt_token_count: 100,
        candidates_token_count: Some(50),
        total_token_count: 150,
        traffic_type: Some("ON_DEMAND".to_string()),
        ..Default::default()
    };

    let json = serde_json::to_string(&usage).unwrap();
    assert!(json.contains("\"promptTokenCount\":100"));
    assert!(json.contains("\"candidatesTokenCount\":50"));
    assert!(json.contains("\"totalTokenCount\":150"));
    assert!(json.contains("\"trafficType\":\"ON_DEMAND\""));
}

#[test]
fn part_function_call_with_thought_signature_deserializes() {
    let json = r#"{
        "functionCall": {
            "id": "call-1",
            "name": "check_flight",
            "args": {
                "flight": "AA100"
            }
        },
        "thoughtSignature": "<Signature_A>"
    }"#;

    let part: Part = serde_json::from_str(json).unwrap();
    let function_call = part.as_function_call().unwrap();
    assert_eq!(function_call.name, "check_flight");
    assert_eq!(function_call.id.as_deref(), Some("call-1"));
    assert_eq!(function_call.args.get("flight").unwrap(), "AA100");
    assert_eq!(part.thought_signature(), Some("<Signature_A>"));
    assert_eq!(
        serde_json::to_value(part).unwrap(),
        serde_json::from_str::<serde_json::Value>(json).unwrap()
    );
}

#[test]
fn vertex_thought_summaries_and_media_metadata_round_trip() {
    let thought =
        serde_json::json!({"text": "Reasoning", "thought": true, "thoughtSignature": "sig-a"});
    let part: Part = serde_json::from_value(thought.clone()).unwrap();
    assert_eq!(part.as_thinking(), Some("Reasoning"));
    assert_eq!(part.as_text(), None);
    assert_eq!(serde_json::to_value(part).unwrap(), thought);

    let media = serde_json::json!({"inlineData": {"mimeType": "image/png", "data": "aGVsbG8="}, "thoughtSignature": "sig-b"});
    let part: Part = serde_json::from_value(media.clone()).unwrap();
    assert_eq!(part.as_inline_data().unwrap().mime_type, "image/png");
    assert_eq!(serde_json::to_value(part).unwrap(), media);

    let transcript =
        serde_json::json!({"audioTranscription": {"text": "Spoken words", "speakerLabel": "1"}});
    let part: Part = serde_json::from_value(transcript.clone()).unwrap();
    assert_eq!(part.as_text(), Some("Spoken words"));
    assert_eq!(part.audio_transcription().unwrap()["speakerLabel"], "1");
    assert_eq!(serde_json::to_value(part).unwrap(), transcript);
}

#[test]
fn finish_reason_handles_new_and_unknown_variants() {
    let blocklist: FinishReason = serde_json::from_str("\"FINISH_REASON_BLOCKLIST\"").unwrap();
    assert!(matches!(blocklist, FinishReason::Blocklist));

    let malformed: FinishReason =
        serde_json::from_str("\"FINISH_REASON_MALFORMED_FUNCTION_CALL\"").unwrap();
    assert!(matches!(malformed, FinishReason::MalformedFunctionCall));

    let unknown: FinishReason = serde_json::from_str("\"FINISH_REASON_FUTURE\"").unwrap();
    assert!(matches!(unknown, FinishReason::Unknown));
}

#[test]
fn test_usage_metadata_serialization_omits_none() {
    let usage =
        UsageMetadata { prompt_token_count: 100, total_token_count: 100, ..Default::default() };

    let json = serde_json::to_string(&usage).unwrap();
    assert!(json.contains("\"promptTokenCount\":100"));
    assert!(!json.contains("candidatesTokenCount"));
    assert!(json.contains("\"totalTokenCount\":100"));
    assert!(!json.contains("trafficType"));
}

#[test]
fn test_usage_metadata_with_modalities() {
    let json = r#"{
        "promptTokenCount": 120,
        "totalTokenCount": 200,
        "modalityTokenCount": {
            "modality.TEXT": {
                "promptTokenCount": 80,
                "candidatesTokenCount": 40,
                "totalTokenCount": 120
            },
            "modality.IMAGE": {
                "promptTokenCount": 40,
                "totalTokenCount": 80
            }
        }
    }"#;

    let usage: UsageMetadata = serde_json::from_str(json).unwrap();
    let modalities = usage.modality_token_count.unwrap();
    let text = modalities.get("modality.TEXT").unwrap();
    assert_eq!(text.prompt_token_count, 80);
    assert_eq!(text.candidates_token_count, Some(40));
    assert_eq!(text.total_token_count, 120);

    let image = modalities.get("modality.IMAGE").unwrap();
    assert_eq!(image.prompt_token_count, 40);
    assert_eq!(image.candidates_token_count, None);
    assert_eq!(image.total_token_count, 80);
}

#[test]
fn test_request_metadata_helpers() {
    let meta = RequestMetadata::new()
        .with_user_id("user-123")
        .with_custom("session", serde_json::json!("abc"));

    assert_eq!(meta.user_id.as_deref(), Some("user-123"));
    assert_eq!(meta.custom.get("session"), Some(&serde_json::json!("abc")));
    assert!(!meta.is_empty());
}

#[test]
fn test_request_metadata_empty() {
    let meta = RequestMetadata::new();
    assert!(meta.is_empty());
    assert!(meta.custom.is_empty());
    assert!(meta.user_id.is_none());
}

#[test]
fn test_part_thinking() {
    let part = Part::thinking("This is my reasoning...");
    if let Part::Thinking { thought } = part {
        assert_eq!(thought, "This is my reasoning...");
    } else {
        panic!("Expected thinking part");
    }
}

#[test]
fn test_grounding_config() {
    let default_config = GroundingConfig::default();
    assert!(default_config.disable_attribution.is_none());

    let with_attribution = GroundingConfig::with_attribution();
    assert_eq!(with_attribution.disable_attribution, Some(false));

    let without_attribution = GroundingConfig::without_attribution();
    assert_eq!(without_attribution.disable_attribution, Some(true));
}

#[test]
fn test_google_search_tool() {
    let tool = Tool::google_search();
    assert_eq!(serde_json::to_value(&tool).unwrap(), serde_json::json!({"googleSearch": {}}));

    let options = GoogleSearchTool::new()
        .exclude_domain("example.com")
        .with_blocking_confidence("BLOCK_MEDIUM_AND_ABOVE")
        .with_search_types(GoogleSearchTypes::web_and_images());
    let expected = serde_json::json!({"googleSearch": {
        "excludeDomains": ["example.com"],
        "blockingConfidence": "BLOCK_MEDIUM_AND_ABOVE",
        "searchTypes": {"webSearch": {}, "imageSearch": {}}
    }});
    assert_eq!(serde_json::to_value(Tool::google_search_with(options)).unwrap(), expected);
    assert!(matches!(
        serde_json::from_value::<Tool>(expected).unwrap(),
        Tool::GoogleSearch { google_search } if google_search.exclude_domains == ["example.com"]
    ));

    let retired = Tool::GoogleSearchRetrieval {
        google_search_retrieval: GroundingConfig::without_attribution(),
    };
    assert_eq!(
        serde_json::to_value(retired).unwrap(),
        serde_json::json!({"googleSearchRetrieval": {}})
    );
}

#[test]
fn finish_reasons_use_the_names_that_vertex_sends() {
    for (name, reason) in [
        ("BLOCKLIST", FinishReason::Blocklist),
        ("PROHIBITED_CONTENT", FinishReason::ProhibitedContent),
        ("IMAGE_PROHIBITED_CONTENT", FinishReason::ImageProhibitedContent),
        ("NO_IMAGE", FinishReason::NoImage),
        ("SPII", FinishReason::SensitivePersonallyIdentifiableInformation),
        ("MALFORMED_FUNCTION_CALL", FinishReason::MalformedFunctionCall),
        ("MODEL_ARMOR", FinishReason::ModelArmor),
        ("IMAGE_SAFETY", FinishReason::ImageSafety),
        ("IMAGE_RECITATION", FinishReason::ImageRecitation),
        ("IMAGE_OTHER", FinishReason::ImageOther),
        ("UNEXPECTED_TOOL_CALL", FinishReason::UnexpectedToolCall),
        ("MALFORMED_RESPONSE", FinishReason::MalformedResponse),
        ("TOO_MANY_TOOL_CALLS", FinishReason::TooManyToolCalls),
    ] {
        assert_eq!(serde_json::from_value::<FinishReason>(name.into()).unwrap(), reason);
        assert_eq!(serde_json::to_value(&reason).unwrap(), name);
    }
    // Values that earlier releases wrote can still be read.
    let old: FinishReason = serde_json::from_str("\"FINISH_REASON_SPII\"").unwrap();
    assert_eq!(old, FinishReason::SensitivePersonallyIdentifiableInformation);
    let new: FinishReason = serde_json::from_str("\"BRAND_NEW\"").unwrap();
    assert_eq!(new, FinishReason::Unknown);
}

#[test]
fn one_unknown_part_does_not_fail_a_reply() {
    let parts = serde_json::json!([
        {"toolCall": {"id": "t1", "toolType": "GOOGLE_SEARCH_WEB", "args": {"queries": ["a"]}},
            "thoughtSignature": "c2ln"},
        {"toolResponse": {"id": "t1", "toolType": "GOOGLE_SEARCH_WEB", "response": {"ok": true}}},
        {"executableCode": {"id": "c1", "language": "PYTHON", "code": "x = 1"}},
        {"codeExecutionResult": {"id": "c1", "outcome": "OUTCOME_OK", "output": ""}},
        {"brandNew": {"value": 1}},
        {"thought": true, "text": "Hmm. "},
        {"text": "It is "},
        {"text": "sunny."}
    ]);
    let reply = serde_json::json!({"candidates": [{"content": {"role": "model", "parts": parts}}]});
    let response: crate::GenerateContentResponse = serde_json::from_value(reply).unwrap();
    let content = &response.candidates[0].content;
    assert!(matches!(&content.parts[4], Part::Other(part) if part["brandNew"]["value"] == 1));
    assert!(matches!(
        content.parts[0].payload(),
        Some(Part::ToolCall { tool_call }) if tool_call.tool_type == "GOOGLE_SEARCH_WEB"
    ));
    assert_eq!(content.parts[0].thought_signature(), Some("c2ln"));
    assert_eq!(response.text().as_deref(), Some("It is sunny."));
    // The parts can be sent back as they came.
    assert_eq!(serde_json::to_value(&content.parts).unwrap(), parts);
}

const DATA_STORE: &str = "projects/p/locations/global/collections/default_collection/dataStores/d";
const RAG_CORPUS: &str = "projects/p/locations/us-central1/ragCorpora/1";

fn built_in_tools() -> Vec<Tool> {
    let mut rag = RetrievalTool::rag_corpus(RAG_CORPUS);
    rag.vertex_rag_store.as_mut().unwrap().rag_retrieval_config = Some(RagRetrievalConfig {
        top_k: Some(3),
        filter: Some(RagRetrievalFilter {
            vector_distance_threshold: Some(0.5),
            ..Default::default()
        }),
        ranking: None,
    });
    vec![
        Tool::url_context(),
        Tool::google_maps(),
        Tool::computer_use(ComputerUseTool {
            excluded_predefined_functions: vec!["drag_and_drop".into()],
            ..ComputerUseTool::browser()
        }),
        Tool::retrieval(RetrievalTool::data_store(DATA_STORE)),
        Tool::retrieval(rag),
        Tool::enterprise_web_search(),
        Tool::ParallelAiSearch {
            parallel_ai_search: ParallelAiSearchTool {
                enable_zero_data_retention: Some(true),
                ..Default::default()
            },
        },
        Tool::ExaAiSearch {
            exa_ai_search: ExaAiSearchTool { api_key: "exa-key".into(), ..Default::default() },
        },
        Tool::Other(serde_json::json!({"brandNew": {}})),
    ]
}

#[test]
fn built_in_tools_serialize_as_documented() {
    let tools = built_in_tools();
    assert!(!format!("{tools:?}").contains("exa-key"));

    let expected = serde_json::json!([
        {"urlContext": {}},
        {"googleMaps": {}},
        {"computerUse": {
            "environment": "ENVIRONMENT_BROWSER",
            "excludedPredefinedFunctions": ["drag_and_drop"]
        }},
        {"retrieval": {"vertexAiSearch": {"datastore": DATA_STORE}}},
        {"retrieval": {"vertexRagStore": {
            "ragResources": [{"ragCorpus": RAG_CORPUS}],
            "ragRetrievalConfig": {"topK": 3, "filter": {"vectorDistanceThreshold": 0.5}}
        }}},
        {"enterpriseWebSearch": {}},
        {"parallelAiSearch": {"enableZeroDataRetention": true}},
        {"exaAiSearch": {"apiKey": "exa-key"}},
        {"brandNew": {}}
    ]);
    assert_eq!(serde_json::to_value(&tools).unwrap(), expected);
    let read: Vec<Tool> = serde_json::from_value(expected.clone()).unwrap();
    assert!(matches!(read[4], Tool::Retrieval { .. }));
    assert_eq!(serde_json::to_value(read).unwrap(), expected);
}

#[test]
fn tool_config_works_without_function_calling() {
    let config = ToolConfig::default()
        .with_retrieval_config(RetrievalConfig {
            lat_lng: Some(LatLng { latitude: 42.5, longitude: -83.75 }),
            language_code: Some("en-US".into()),
        })
        .with_server_side_tool_invocations(true);
    assert_eq!(
        serde_json::to_value(config).unwrap(),
        serde_json::json!({
            "retrievalConfig": {
                "latLng": {"latitude": 42.5, "longitude": -83.75}, "languageCode": "en-US"},
            "includeServerSideToolInvocations": true
        })
    );
    assert_eq!(
        serde_json::to_value(ToolConfig::any()).unwrap(),
        serde_json::json!({"functionCallingConfig": {"mode": "ANY"}})
    );
}

fn config_with_new_fields() -> GenerationConfig {
    GenerationConfig {
        seed: Some(7),
        presence_penalty: Some(0.5),
        frequency_penalty: Some(-0.5),
        response_logprobs: Some(true),
        logprobs: Some(3),
        audio_timestamp: Some(true),
        response_modalities: Some(vec![ResponseModality::Text, ResponseModality::Video]),
        routing_config: Some(RoutingConfig {
            auto_mode: Some(AutoRoutingMode { model_routing_preference: "BALANCED".into() }),
            manual_mode: None,
        }),
        ..GenerationConfig::model_defaults()
    }
    .with_thinking_level(ThinkingLevel::XHigh)
    .with_media_resolution(MediaResolution::High)
    .with_response_format(ResponseFormat::json_schema(serde_json::json!({"type": "object"})))
    .with_extra("enableAffectiveDialog", true.into())
}

#[test]
fn new_request_and_generation_fields_serialize_as_documented() {
    let request = crate::GenerateContentRequest::new("Hi")
        .with_generation_config(config_with_new_fields())
        .with_label("team", "search")
        .with_output_uri_prefix("gs://bucket/out/")
        .with_model_armor(crate::ModelArmorConfig {
            prompt_template_name: Some("projects/p/locations/l/templates/t".into()),
            response_template_name: None,
        })
        .with_extra("brandNew", 1.into());
    let expected = serde_json::json!({
        "contents": [{"role": "user", "parts": [{"text": "Hi"}]}],
        "generationConfig": {
            "seed": 7, "presencePenalty": 0.5, "frequencyPenalty": -0.5,
            "responseLogprobs": true, "logprobs": 3, "audioTimestamp": true,
            "responseModalities": ["TEXT", "VIDEO"],
            "routingConfig": {"autoMode": {"modelRoutingPreference": "BALANCED"}},
            "thinkingConfig": {"thinkingLevel": "XHIGH"},
            "mediaResolution": "MEDIA_RESOLUTION_HIGH",
            "responseFormat": [
                {"text": {"mimeType": "APPLICATION_JSON", "schema": {"type": "object"}}}],
            "enableAffectiveDialog": true
        },
        "labels": {"team": "search"},
        "outputConfig": {"outputUriPrefix": "gs://bucket/out/"},
        "modelArmorConfig": {"promptTemplateName": "projects/p/locations/l/templates/t"},
        "brandNew": 1
    });
    assert_eq!(serde_json::to_value(&request).unwrap(), expected);
    let read: crate::GenerateContentRequest = serde_json::from_value(expected.clone()).unwrap();
    assert_eq!(read.generation_config.as_ref().unwrap().extra.len(), 1);
    assert_eq!(serde_json::to_value(read).unwrap(), expected);
}

#[test]
fn replies_keep_usage_details_and_response_fields() {
    let reply = serde_json::json!({
        "candidates": [{
            "content": {"role": "model", "parts": [{"text": "Hi"}]},
            "finishReason": "STOP",
            "finishMessage": "Done",
            "safetyRatings": [{
                "category": "HARM_CATEGORY_HARASSMENT", "probability": "NEGLIGIBLE",
                "probabilityScore": 0.125, "severity": "HARM_SEVERITY_NEGLIGIBLE",
                "severityScore": 0.25}],
            "citationMetadata": {"citations": [
                {"startIndex": 1, "endIndex": 9, "uri": "https://example.com", "license": "mit",
                    "publicationDate": {"year": 2024, "month": 1, "day": 2}}]},
            "urlContextMetadata": {"urlMetadata": [{
                "retrievedUrl": "https://example.com",
                "urlRetrievalStatus": "URL_RETRIEVAL_STATUS_SUCCESS"}]},
            "avgLogprobs": -0.5,
            "logprobsResult": {
                "chosenCandidates": [{"token": "Hi", "tokenId": 2, "logProbability": -0.5}],
                "topCandidates": [{"candidates": [
                    {"token": "Hi", "tokenId": 2, "logProbability": -0.5}]}]}
        }],
        "usageMetadata": {
            "promptTokenCount": 100, "candidatesTokenCount": 20, "totalTokenCount": 180,
            "thoughtsTokenCount": 50, "cachedContentTokenCount": 80, "toolUsePromptTokenCount": 10,
            "promptTokensDetails": [{"modality": "TEXT", "tokenCount": 90},
                {"modality": "IMAGE", "tokenCount": 10}],
            "cacheTokensDetails": [{"modality": "TEXT", "tokenCount": 80}],
            "candidatesTokensDetails": [{"modality": "TEXT", "tokenCount": 20}],
            "toolUsePromptTokensDetails": [{"modality": "TEXT", "tokenCount": 10}],
            "trafficType": "ON_DEMAND"
        },
        "modelVersion": "gemini-3.8-flash",
        "responseId": "kcrbaPHHI_zEptQPrqzc4AI",
        "createTime": "2026-12-29T12:18:25.582641Z"
    });
    let response: crate::GenerateContentResponse = serde_json::from_value(reply.clone()).unwrap();
    let usage = response.usage_metadata.as_ref().unwrap();
    assert_eq!(usage.thoughts_token_count, Some(50));
    assert_eq!(usage.cached_content_token_count, Some(80));
    assert_eq!(usage.prompt_tokens_details[1].modality, "IMAGE");
    assert!(!response.is_blocked());
    assert_eq!(serde_json::to_value(&response).unwrap(), reply);

    let chunk: crate::StreamingResponse = serde_json::from_value(reply.clone()).unwrap();
    assert_eq!(chunk.finish_reason(), Some(&FinishReason::Stop));
    assert_eq!(serde_json::to_value(&chunk).unwrap(), reply);
}

#[test]
fn refused_prompts_say_why() {
    let reply = serde_json::json!({
        "promptFeedback": {"blockReason": "PROHIBITED_CONTENT", "blockReasonMessage": "Refused"},
        "usageMetadata": {"promptTokenCount": 7, "totalTokenCount": 7}
    });
    let response: crate::GenerateContentResponse = serde_json::from_value(reply.clone()).unwrap();
    assert!(response.is_blocked());
    assert_eq!(response.block_reason(), Some("PROHIBITED_CONTENT"));
    assert_eq!(response.text(), None);
    let chunk: crate::StreamingResponse = serde_json::from_value(reply).unwrap();
    assert_eq!(chunk.block_reason(), Some("PROHIBITED_CONTENT"));
}

#[test]
fn media_parts_carry_their_options() {
    let video = Part::file_data("gs://bucket/talk.mp4".into(), "video/mp4".into())
        .with_video_metadata(VideoMetadata {
            start_offset: Some("10s".into()),
            end_offset: Some("25.5s".into()),
            fps: Some(5.0),
            ..Default::default()
        })
        .with_media_resolution(MediaResolution::Low)
        .with_media_processing("AGENTIC");
    let mask = Part::inline_data("AA==", "image/png").with_image_reference_type("MASK");
    let document =
        Part::inline_data("AA==", "application/pdf").with_document_metadata(DocumentMetadata {
            start_page: Some(2),
            end_page: Some(3),
            ..Default::default()
        });
    let sheet =
        Part::inline_data("AA==", "text/csv").with_spreadsheet_metadata(SpreadsheetMetadata {
            visible_cells: Some("A1:D10".into()),
            ..Default::default()
        });
    let audio = Part::inline_data("AA==", "audio/wav")
        .with_audio_metadata(AudioMetadata { start_offset: Some("1s".into()), end_offset: None });
    assert_eq!(mask.as_inline_data().unwrap().mime_type, "image/png");

    let expected = serde_json::json!([
        {"fileData": {"fileUri": "gs://bucket/talk.mp4", "mimeType": "video/mp4"},
            "videoMetadata": {"startOffset": "10s", "endOffset": "25.5s", "fps": 5.0},
            "mediaResolution": {"level": "MEDIA_RESOLUTION_LOW"}, "mediaProcessing": "AGENTIC"},
        {"inlineData": {"data": "AA==", "mimeType": "image/png"},
            "imageMetadata": {"referenceType": "MASK"}},
        {"inlineData": {"data": "AA==", "mimeType": "application/pdf"},
            "documentMetadata": {"startPage": 2, "endPage": 3}},
        {"inlineData": {"data": "AA==", "mimeType": "text/csv"},
            "spreadsheetMetadata": {"visibleCells": "A1:D10"}},
        {"inlineData": {"data": "AA==", "mimeType": "audio/wav"},
            "audioMetadata": {"startOffset": "1s"}}
    ]);
    let parts = [video, mask, document, sheet, audio];
    assert_eq!(serde_json::to_value(&parts).unwrap(), expected);
    let read: Vec<Part> = serde_json::from_value(expected.clone()).unwrap();
    assert_eq!(serde_json::to_value(read).unwrap(), expected);
}
