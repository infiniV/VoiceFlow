//! With the switch on, no request to a provider reaches a server. The switch is one per process, so this file has one
//! test.

mod common;

use common::{ok, start};
use serde_json::json;
use vf_core::{LlmRequest, Provider, ProviderId, ProviderKind};
use vf_llm::{LlmError, generator_with_key, list_models_with_key, probe_latency};

#[tokio::test]
async fn no_provider_is_asked_while_offline() {
    let mock = start(|_| ok(json!({ "data": [{ "id": "m" }] }))).await;
    let provider = |kind| Provider {
        id: ProviderId("mock".into()),
        kind,
        name: "Mock".into(),
        base_url: mock.url.clone(),
        default_model: None,
    };
    let key = || Some("sk-test".to_string());
    let kinds = [ProviderKind::OpenAiCompatible, ProviderKind::Anthropic];
    // Made while the network was allowed, used after.
    let made = kinds.map(|k| generator_with_key(&provider(k), "m", key()).unwrap());

    vf_net::set_offline(true);
    for (kind, llm) in kinds.into_iter().zip(made) {
        let req = LlmRequest { system: String::new(), user: "words".into(), max_tokens: 9, timeout_ms: 2_000 };
        let errors = [
            llm.complete(req).await.unwrap_err(),
            probe_latency(llm.as_ref()).await.unwrap_err(),
            list_models_with_key(&provider(kind), key()).await.unwrap_err(),
        ];
        for e in errors {
            assert_eq!(e.downcast_ref::<LlmError>(), Some(&LlmError::Offline), "{e:#}");
        }
    }
    assert!(mock.requests().is_empty(), "a request got out");

    vf_net::set_offline(false);
    assert_eq!(list_models_with_key(&provider(kinds[0]), key()).await.unwrap(), ["m"]);
    assert_eq!(mock.requests().len(), 1);
}
