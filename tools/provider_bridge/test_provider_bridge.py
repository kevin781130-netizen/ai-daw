import json
import threading
import unittest
import urllib.request
import urllib.error
from provider_bridge import Bridge, convert, request_parts, loads

class Fake:
    def __init__(self):
        self.calls = 0
    def run(self, messages, tools):
        self.calls += 1
        return {"content": "", "tool_calls": [{"name": "add_notes", "arguments_json": '{"notes":[]}'}]}

class BridgeTest(unittest.TestCase):
    def test_reject_unadvertised(self):
        with self.assertRaises(ValueError):
            convert({"content": "", "tool_calls": [{"name": "shell", "arguments_json": "{}"}]}, {"add_notes"})
    def test_reject_nonobject_and_duplicate(self):
        for raw in ["[]", '{"a":1,"a":2}', '{"x":NaN}']:
            with self.assertRaises(ValueError):
                convert({"content": "", "tool_calls": [{"name": "add_notes", "arguments_json": raw}]}, {"add_notes"})
    def test_wrong_model(self):
        with self.assertRaises(ValueError):
            request_parts({"model": "other", "messages": [{}]}, "codex-cli")
    def test_empty_output(self):
        with self.assertRaises(ValueError):
            convert({"content": "", "tool_calls": []}, set())
    def test_http_and_sse(self):
        for provider, alias in [("codex", "codex-cli"), ("claude", "claude-code-cli")]:
            fake = Fake()
            token = "test-token-at-least-24-characters"
            with Bridge(0, token, provider, fake) as server:
                thread = threading.Thread(target=server.serve_forever, daemon=True)
                thread.start()
                try:
                    root = f"http://127.0.0.1:{server.server_port}/v1"
                    with self.assertRaises(urllib.error.HTTPError) as err:
                        urllib.request.urlopen(root + "/models")
                    self.assertEqual(err.exception.code, 401)
                    headers = {"Authorization": "Bearer " + token}
                    with urllib.request.urlopen(urllib.request.Request(root + "/models", headers=headers)) as response:
                        self.assertEqual(json.load(response)["data"][0]["id"], alias)
                    payload = {"model": alias, "messages": [{"role": "user", "content": "test"}],
                               "tools": [{"type": "function", "function": {"name": "add_notes"}}], "stream": True}
                    req = urllib.request.Request(root + "/chat/completions", data=json.dumps(payload).encode(), headers=headers)
                    with urllib.request.urlopen(req) as response:
                        data = response.read().decode()
                    chunk = loads(data.splitlines()[0][6:])
                    self.assertEqual(chunk["choices"][0]["delta"]["tool_calls"][0]["function"]["name"], "add_notes")
                    self.assertIn("[DONE]", data)
                    self.assertEqual(fake.calls, 1)
                finally:
                    server.shutdown()
                    thread.join()
if __name__ == "__main__":
    unittest.main()
