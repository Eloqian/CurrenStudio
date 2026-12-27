import unittest
from uaf_session_report import evidence


def tick(frame, **kw):
    return dict(segment="first", line=frame, frame_id=frame, time_ms=frame * 1000,
                scene="training", model={"breeder":"hash"},
                advice={"engine":"uaf_onnx_cpu_breeder", "source":"model"},
                **kw)


class ReplayTest(unittest.TestCase):
    def test_rule_overrides_visible_model_and_later_receipt_is_attributed_to_source_turn(self):
        result = evidence([
            tick(4, turn=13, action_source="onnx"),
            tick(5, turn=13, action_source="rules_save_consultation", dispatch="sent",
                 intent={"action_key":"key", "kind":"consumable_tap"}),
            tick(9, turn=14, receipt={"action_key":"key", "kind":"commit_training"}),
        ])
        self.assertEqual(result["turns"][0]["routes"], ["rules_save_consultation"])
        self.assertEqual(result["turns"][0]["receipts"], ["commit_training"])
        self.assertEqual(result["actions"][0]["receipt_frame"], 9)
        self.assertEqual(result["actions"][0]["adapter"], "model")
        self.assertIsNone(result["actions"][0]["model_sha256"])
        self.assertFalse(result["unconfirmed"])

    def test_possible_contact_is_not_success(self):
        result = evidence([
            tick(1, turn=13, action_source="onnx", dispatch="possible_contact",
                 intent={"action_key":"key", "kind":"consumable_tap"}),
            tick(3, turn=13, incomplete_from=2),
        ])
        self.assertEqual(result["unconfirmed"], ["key"])
        self.assertFalse(result["turns"][0]["routes"])
        self.assertEqual(len(result["incomplete"]), 1)
        self.assertEqual(result["actions"][0]["model_sha256"], "hash")
