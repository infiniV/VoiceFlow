mod common;

mod command {
    use super::common::{Reply, assert_golden, ok, start};
    use serde_json::json;
    use vf_llm::{Anthropic, OpenAiCompatible};

    fn chat_reply(text: &str) -> Reply {
        ok(json!({
            "id": "chatcmpl-1",
            "object": "chat.completion",
            "choices": [{ "index": 0, "message": { "role": "assistant", "content": text }, "finish_reason": "stop" }]
        }))
    }

    fn messages_reply(text: &str) -> Reply {
        ok(json!({
            "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-haiku-5-5",
            "content": [{ "type": "text", "text": text }], "stop_reason": "end_turn",
            "usage": { "input_tokens": 10, "output_tokens": 3 }
        }))
    }

    #[tokio::test]
    async fn edit_request_golden() {
        let reply = "Could you send me the report by Friday?";
        let mock =
            start(move |r| if r.path.ends_with("/messages") { messages_reply(reply) } else { chat_reply(reply) }).await;
        let oa = OpenAiCompatible::new(&mock.url, None, "llama3.2");
        let an = Anthropic::new(&mock.url, "k".into(), "claude-haiku-5-5");
        let sel = Some("  send me the report by friday  ");
        let ins = "make this more formal and polite";
        assert_eq!(vf_llm::edit_selection(&oa, sel, ins).await.unwrap(), reply);
        assert_eq!(vf_llm::edit_selection(&an, sel, ins).await.unwrap(), reply);
        let reqs = mock.requests();
        assert_eq!(reqs.len(), 2);
        assert_golden("openai_command", &reqs[0].json());
        assert_golden("anthropic_command", &reqs[1].json());
    }

    #[tokio::test]
    async fn no_selection_writes_new_text() {
        let mock = start(|_| chat_reply("Thank you for the invitation, but I can't make it.")).await;
        let llm = OpenAiCompatible::new(&mock.url, None, "m");
        for sel in [None, Some("   ")] {
            let out = vf_llm::edit_selection(&llm, sel, "write a polite decline").await.unwrap();
            assert_eq!(out, "Thank you for the invitation, but I can't make it.");
        }
        let reqs = mock.requests();
        for r in &reqs {
            let user = r.json()["messages"][1]["content"].as_str().unwrap().to_owned();
            assert_eq!(user, "<instruction>\nwrite a polite decline\n</instruction>");
        }
        assert!(vf_llm::edit_selection(&llm, None, "  ").await.is_err());
        assert_eq!(mock.requests().len(), 2, "an empty instruction is never sent");
    }

    #[tokio::test]
    async fn strips_wrapping_quotes_and_preamble() {
        let replies = [
            "Here is the rewritten text:\n\n\"- Milk\n- Eggs\"",
            "<think>bullets</think>Sure! Here's your list:\n- Milk\n- Eggs",
            "\u{201c}- Milk\n- Eggs\u{201d}",
            "```\n- Milk\n- Eggs\n```",
        ];
        for reply in replies {
            let mock = start(move |_| chat_reply(reply)).await;
            let llm = OpenAiCompatible::new(&mock.url, None, "m");
            let out =
                vf_llm::edit_selection(&llm, Some("milk and eggs"), "turn this into a bullet list").await.unwrap();
            assert_eq!(out, "- Milk\n- Eggs", "reply {reply:?}");
        }
        let mock = start(|_| chat_reply("  \"\"  ")).await;
        let llm = OpenAiCompatible::new(&mock.url, None, "m");
        assert!(vf_llm::edit_selection(&llm, Some("x"), "delete it").await.is_err());
    }
}
