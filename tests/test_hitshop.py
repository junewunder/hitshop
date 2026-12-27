import json
import tempfile
import unittest
from argparse import Namespace
from contextlib import chdir
from pathlib import Path
from unittest.mock import patch

from PIL import Image

from hitshop.build import build, exclusive
from hitshop.cli import capture, execute
from hitshop.core import Blocked, affected, case, judge, replay, slug, sources, workspace, write
from hitshop.images import compare, visibility


class Project(unittest.TestCase):
    def setUp(self):
        t = tempfile.TemporaryDirectory()
        self.addCleanup(t.cleanup)
        self.enterContext(chdir(t.name))
        self.p = Path("move.toml")
        self.doc = "frames=2\n[[expect]]\nframe=1\nhit=true\n"
        self.p.write_text(self.doc)
        self.a = Path("a")
        self.b = Path("b")
        self.out = Path("output")
        for path in (self.a, self.b, self.out):
            path.mkdir()
        for path in (self.a, self.b):
            Image.new("RGBA", (12, 12), "black").save(path / "1.png")

    def test_boolean_is_not_a_number(self):
        r = judge(case(self.p), [dict(frame=1, hit=1), dict(frame=2, hit=True)])
        self.assertEqual(r["failures"][0]["frame"], 1)

    def test_missing_sample(self):
        self.assertEqual(judge(case(self.p), [dict(frame=1, hit=True)])["status"], "blocked")

    def test_missing_trace(self):
        self.assertEqual(replay(self.p)["status"], "untested")

    def test_duplicate_tick(self):
        with self.assertRaises(ValueError):
            judge(case(self.p), [dict(frame=1)] * 2)

    def test_reject_bad_case(self):
        for extra in (
            "tol=-1",
            "hitt=true",
            "[[at]]\nframe=3\nx=1",
            "[[input]]\nframe=1\nhold=3",
            "[[input]]\nframe=1\nstick=[2,0]",
            "[[expect]]\nframe=1\nhit=false",
        ):
            self.p.write_text(self.doc + extra)
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                case(self.p)

    def test_interaction_and_tolerance(self):
        self.p.write_text(self.doc + '[[at]]\nframe=2\n"p2.damage"=5\n"p3.shield"=6\ntol=0.25')
        trace = [
            dict(frame=1, hit=True),
            {"frame": 2, "hit": True, "p2.damage": 5.25, "p3.shield": 6},
        ]
        self.assertEqual(judge(case(self.p), trace)["status"], "pass")
        trace[1]["p2.damage"] = 5.26
        self.assertEqual(judge(case(self.p), trace)["status"], "fail")

    def test_pending(self):
        self.p.write_text('pending="still designing"\n' + self.doc)
        self.assertEqual(
            judge(case(self.p), [dict(frame=f, hit=True) for f in (1, 2)])["status"], "pending"
        )

    def test_one_alpha_pixel(self):
        im = Image.new("RGBA", (12, 12), "black")
        im.putpixel((3, 4), (0, 0, 0, 254))
        im.save(self.b / "1.png")
        row = compare(self.a, self.b, self.out)["frames"][0]
        self.assertEqual((row["changed"], row["bounds"]), (1, (3, 4, 4, 5)))

    def test_missing_pair(self):
        Image.new("RGB", (12, 12)).save(self.a / "2.png")
        with self.assertRaisesRegex(ValueError, "unpaired"):
            compare(self.a, self.b, self.out)

    def test_different_canvas(self):
        Image.new("RGB", (12, 11)).save(self.a / "1.png")
        with self.assertRaisesRegex(ValueError, "dimensions"):
            compare(self.a, self.b, self.out)

    def test_duplicate_frame(self):
        Image.new("RGB", (12, 12)).save(self.a / "01.png")
        with self.assertRaisesRegex(ValueError, "duplicate"):
            compare(self.a, self.b, self.out)

    def test_report_escapes_html(self):
        compare(self.a, self.b, self.out, [dict(frame=1, state="</script><b>bad")])
        self.assertNotIn("</script><b>", (self.out / "index.html").read_text())

    def test_spawned_but_dark(self):
        self.p.write_text("frames=1\n[[at]]\nframe=1\neffect=true")
        self.assertEqual(judge(case(self.p), [dict(frame=1, effect=True)])["status"], "pass")
        self.assertEqual(visibility(self.a, dict(frames=[1]))["status"], "fail")

    def test_blink_and_incomplete(self):
        Image.new("RGB", (12, 12), "red").save(self.a / "2.png")
        self.assertEqual(visibility(self.a, dict(frames=[2, 3]))["status"], "pass")
        self.assertEqual(visibility(self.a, dict(frames=[2, 3], mode="all"))["status"], "blocked")
        self.assertEqual(visibility(self.a, dict(frames=[2], mode="onset"))["status"], "pass")
        self.assertEqual(visibility(self.a, dict(frames=[1]))["next_lit"], 2)

    def test_reference_controls(self):
        Image.new("RGB", (12, 12), "white").save(self.a / "background.png")
        Image.new("RGB", (12, 12), "white").save(self.a / "1.png")
        self.assertEqual(visibility(self.a, dict(frames=[1]))["peak"], 0)

    def test_roster_changes(self):
        roster = {"a": {"shared": ["rig"]}, "b": {"depends": ["a"]}, "c": {}}
        self.assertEqual(affected(roster, ["shared/rig"]), ["a", "b"])
        self.assertEqual(affected(roster, ["characters/c/cases/jab.toml"]), ["c"])
        self.assertEqual(affected(roster, ["unknown"]), ["a", "b", "c"])

    def test_ids_and_duplicates(self):
        for name in ("..", "/tmp", "a/b", "-opt"):
            with self.assertRaises(ValueError):
                slug(name)
        for name in ("a", "b"):
            root = Path("characters") / name
            root.mkdir(parents=True)
            (root / "character.toml").write_text(f'id="{name}"\nmod=123')
        with self.assertRaisesRegex(ValueError, "duplicate"):
            workspace()

    def test_lock_release(self):
        with exclusive(self.a):
            with self.assertRaises(Blocked):
                with exclusive(self.a):
                    pass
        with exclusive(self.a):
            pass

    def test_signoff_stales(self):
        report = self.out / "report.json"
        write(report, {"status": "pass"})
        a = Namespace(op="review", report=report, decision="approve", note="seen")
        execute(a)
        a.decision = "status"
        self.assertEqual(execute(a)["status"], "approve")
        write(report, {"status": "fail"})
        self.assertEqual(execute(a)["status"], "stale")

    def test_runtime_contract(self):
        import sys

        provider = Path("provider.py")
        provider.write_text("""import sys,json
from pathlib import Path
p=Path(sys.argv[1])
assert json.loads((p/'request.json').read_text())['case']['frames']==2
(p/'trace.json').write_text(json.dumps([dict(frame=f,hit=True) for f in (1,2)]))
(p/'capture.json').write_text(json.dumps(dict(build='test',adapter='fixture')))
""")
        with patch("hitshop.cli.config", return_value={"runtime": [sys.executable, str(provider)]}):
            result = capture({"test": {}}, "test", self.p)
            self.assertEqual(result["status"], "pass")

    def test_cache_checks_inputs_outputs_and_failure(self):
        root = Path("shared")
        root.mkdir()
        rig = root / "rig.toml"
        (root / 'source.blend').write_text('test input')
        rig.write_text('action="a"\nsource="shared/source.blend"')
        roster = {"a": dict(rig="rig.toml", shared=["rig.toml"])}

        def fake(command, folder, label):
            if label == "export":
                write(folder / "rig.json", {})
                for f in ("mesh.fbx", "clip.fbx"):
                    (folder / f).write_text("ok")

        with (
            patch("hitshop.build.shutil.which", return_value=str(self.p)),
            patch("hitshop.build.run", side_effect=fake) as runner,
        ):
            first = build(roster, "a")
            self.assertTrue(build(roster, "a")["cached"])
            (Path(first["folder"]) / "clip.fbx").unlink()
            second = build(roster, "a")
            self.assertNotEqual(first["run"], second["run"])
            rig.write_text('action="b"\nsource="shared/source.blend"')
            runner.side_effect = ValueError("export failed")
            with self.assertRaises(ValueError):
                build(roster, "a")
            self.assertEqual(
                json.loads(Path("out/a/build/latest.json").read_text())["run"], second["run"]
            )
            self.assertNotEqual(
                second["inputs"]["shared/rig.toml"], sources(roster, "a")["shared/rig.toml"]
            )

    def test_stale_recorded_evidence(self):
        trace = Path("trace.json")
        write(trace, [dict(frame=1, hit=True), dict(frame=2, hit=True)])
        write(trace.with_suffix(".meta.json"), {"case": "old"})
        self.assertEqual(replay(self.p, trace)["status"], "stale")

    def test_asset_routes_and_capsules(self):
        from hitshop.quality import validate

        clips = {"grounded_animation": dict(frames=15, seconds=0.25)}
        rows = {
            "ATT_jab": dict(
                windows=[
                    dict(key="hit", length=8, cancels=[]),
                    dict(key="cancel", length=18, cancels=[]),
                ],
                clips=clips,
            ),
            "HB_arm": dict(bodies=[dict(bone="arm", shapes=["SphylElems"])]),
        }
        spec = {"ATT_jab": dict(route=["hit"], frames=8, last_frame={"grounded_animation": 15})}
        self.assertEqual(validate(rows, spec)["status"], "pass")
        rows["HB_arm"]["bodies"][0]["shapes"] = ["BoxElems"]
        clips["grounded_animation"]["seconds"] = 1
        spec["ATT_jab"]["frames"] = 6
        self.assertEqual(len(validate(rows, spec)["issues"]), 3)

    def test_roster_budget(self):
        from hitshop.quality import budget

        Path("limits.toml").write_text("article_limit=2\nclip_warning=3")
        self.assertEqual(budget({"a": {}})["status"], "incomplete")
        self.assertEqual(
            budget({"a": {"articles": ["Pip"]}, "b": {"articles": ["pip"]}})["status"], "fail"
        )
        r = budget({"a": {"articles": [], "clips": 4}})
        self.assertEqual(r["status"], "pass")
        self.assertTrue(r["warnings"])

    def test_costs(self):
        from hitshop.quality import costs

        path = Path("time.json")
        write(path, {"case": [10, 5, 9]})
        self.assertEqual(costs(path)["case"]["median_ms"], 9)

    def test_staged_capture_is_not_live(self):
        with patch("hitshop.cli.config", return_value={}), self.assertRaises(Blocked):
            capture({"test": {}}, "test", self.p)

    def test_missing_reference_layer(self):
        fx = Path("fx")
        fx.mkdir()
        Image.new("RGB", (12, 12)).save(fx / "2.png")
        with self.assertRaisesRegex(ValueError, "isolated"):
            compare(self.a, self.b, self.out, layer=fx)

    def test_tas_player_timing(self):
        from hitshop.tas import script

        data = script(
            {
                "input": [
                    {"frame": 2, "buttons": ["attack"], "stick": [0.5, 0]},
                    {"frame": 2, "player": 2, "buttons": ["shield"], "hold": 3},
                ]
            },
            ["one", "two"],
            120,
        )
        p1, p2 = data["players"]
        self.assertEqual(p1["inputs"][0]["startFrame"], 121)
        self.assertEqual(p1["inputs"][0]["buttons"], ["A"])
        self.assertEqual(p2["inputs"][0]["leftTrigger"], 1.0)

    def test_tas_missing_player_or_overlap(self):
        from hitshop.tas import script

        first = {"frame": 1, "buttons": ["attack"], "hold": 3}
        for other in (dict(first, player=2), dict(first, frame=2)):
            with self.assertRaises(ValueError):
                script({"input": [first, other]}, ["one"], 120)

    def test_gui_failure_reports_a_dark_active_component(self):
        from hitshop.cli import finish_effect

        write(self.out / "isolate.json", dict(active={"1": True}))
        (self.out / "0001.rgb").write_bytes(bytes(256 * 256 * 3))
        result = finish_effect(self.out, "rig", Path("spark.toml"), dict(frames=[1]))
        self.assertEqual(result["reason"], "active but dark")
        self.assertEqual(result["status"], "fail")
