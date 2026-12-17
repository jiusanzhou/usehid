import importlib.metadata
import json
import unittest

import usehid


class UsehidSmokeTests(unittest.TestCase):
    def test_installed_module_and_distribution_are_available(self):
        self.assertTrue(usehid.__file__)
        self.assertTrue(importlib.metadata.version("usehid"))

    def test_invalid_json_returns_an_error_result(self):
        agent = usehid.AgentHID()
        result = json.loads(agent.execute_json("{"))
        self.assertFalse(result["success"])

    def test_failsafe_status_does_not_create_a_device(self):
        agent = usehid.AgentHID()
        result = agent.execute({"action": "failsafe_status"})
        self.assertTrue(result["success"])
        self.assertIn("enabled", result)
        self.assertIn("triggered", result)


if __name__ == "__main__":
    unittest.main()
