import json
from pathlib import Path
import unittest

import usehid


FIXTURE = Path(__file__).parents[2] / "fixtures" / "agent" / "v1" / "contract.json"


class AgentV1ContractTests(unittest.TestCase):
    def test_shared_contract(self):
        contract = json.loads(FIXTURE.read_text(encoding="utf-8"))
        self.assertTrue(contract["cases"])

        for case in contract["cases"]:
            with self.subTest(case=case["name"]):
                request = case["input"]
                if not isinstance(request, str):
                    request = json.dumps(request, separators=(",", ":"))
                result = json.loads(usehid.AgentHID().execute_json(request))
                self.assertEqual(result["success"], case["success"])
                self.assertEqual(result["error"], case["error"])
                if case["success"]:
                    self.assertNotIn("message", result)
                else:
                    self.assertTrue(result["message"])
                for field, expected in case.get("fields", {}).items():
                    self.assertEqual(result.get(field), expected)

    def test_dict_entry_point_uses_the_same_contract(self):
        result = usehid.AgentHID().execute(
            {"action": "failsafe_status", "unknown": True}
        )
        self.assertFalse(result["success"])
        self.assertEqual(result["error"], "invalid_params")


if __name__ == "__main__":
    unittest.main()
