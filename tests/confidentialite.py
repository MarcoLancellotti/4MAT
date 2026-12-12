import importlib.util
from pathlib import Path
import tempfile
import shutil
import json
import unittest
import os
from unittest.mock import patch
from PIL import Image, PngImagePlugin

root = Path(__file__).resolve().parents[1]
loader = importlib.util.spec_from_file_location("gate", root/"scripts/controle-confidentialite.py")
gate = importlib.util.module_from_spec(loader)
loader.loader.exec_module(gate)


class PrivacyTests(unittest.TestCase):
    def test_local_namesakes_and_frontend(self):
        names,pins = gate.configuration()
        for profile in ("Marco","Lancellotti","Marco Lancellotti","David","Daniel","Public","test","User","Jean","Admin","Neutral987"):
            with self.subTest(profile=profile), patch.dict(os.environ, USERNAME=profile, COMPUTERNAME=profile), patch.object(Path, "home", return_value=Path(profile)):
                gate.resources(root/"src-tauri/resources", names, pins)
                if (root/"dist-light").is_dir():
                    gate.frontend(root/"public",root/"dist-light")
                gate.inspect("administrator user-select userà".encode())
                for text in (f"host={profile}",f"C:\\Users\\{profile}\\temp",f"author: {profile}"):
                    with self.assertRaises(gate.Rejected):
                        gate.inspect(text.encode("utf-16le"))

    def test_explicit_always_wins_and_credits_are_pinned(self):
        credit = root/"src-tauri/resources/licenses/FFmpeg-Complement.txt"
        with patch.dict(os.environ, FOURMAT_PRIVATE_MARKERS="Marco"):
            with self.assertRaises(gate.Rejected):
                gate.inspect_file(credit,notice=True)
        with self.assertRaises(gate.Rejected):
            gate.inspect_file(credit,["Bodrato"],notice=True)
        with tempfile.TemporaryDirectory() as d:
            other = Path(d)/credit.name
            other.write_bytes(credit.read_bytes()+b" ")
            with self.assertRaises(gate.Rejected):
                gate.inspect_file(other,notice=True)

    def test_inferred_names_in_compressed_metadata(self):
        with tempfile.TemporaryDirectory() as d:
            for field in ("USERNAME","COMPUTERNAME","HOME"):
                env = {field:"Jean"} if field!="HOME" else {}
                with patch.dict(os.environ,**env),patch.object(Path,"home",return_value=Path("Jean" if not env else "Else")):
                    info=PngImagePlugin.PngInfo()
                    info.add_text("Author","Jean",zip=True)
                    path=Path(d)/"test.png"
                    Image.new("RGB",(2,2)).save(path,pnginfo=info)
                    with self.assertRaises(gate.Rejected):
                        gate.inspect_file(path)

    def test_private_context_in_exports(self):
        for message in ("Conversation interne",r"D:\Users\Exemple\video","Bearer "+"a"*30):
            for enc in ("utf-16be","utf-16le","utf-8"):
                with self.assertRaises(gate.Rejected):
                    gate.inspect(message.encode(enc))

    def test_credit_is_not_a_global_exemption(self):
        credit=gate.BYLINES[1].encode()
        with patch.dict(os.environ,USERNAME="Marco"):
            gate.inspect(credit, location="README.md")
            for bad in [b"host=Marco",b"Marco",b"Marco Lancellotti",credit,b"Bearer "+b"q"*32]:
                with self.assertRaises(gate.Rejected):
                    gate.inspect(credit+b"\n"+bad,location="README.md")
            with self.assertRaises(gate.Rejected):
                gate.inspect(credit)
            with self.assertRaises(gate.Rejected):
                gate.inspect(credit,["Marco"],location="README.md")

    def test_reviewed_export_and_namesakes(self):
        manifest="scripts/repository-files.json"
        files=json.loads((root/manifest).read_text(encoding="utf-8"))
        with tempfile.TemporaryDirectory() as d:
            target=Path(d)
            for name in [manifest,*files]:
                (target/name).parent.mkdir(parents=True,exist_ok=True)
                shutil.copyfile(root/name,target/name)
            for profile in ("Marco","Lancellotti","Marco Lancellotti","Public","test","User","David","Daniel"):
                with self.subTest(profile=profile), patch.dict(os.environ, USERNAME=profile):
                    gate.presentation(target)
            with patch.dict(os.environ, USERNAME="Marco"):
                readme=target/"README.md"
                readme.write_bytes(readme.read_bytes()+b"\nhost=Marco")
                with self.assertRaises(gate.Rejected):
                    gate.presentation(target)
                with self.assertRaises(gate.Rejected):
                    gate.inspect(readme.read_bytes(),location="README.md",reviewed_doc=True)
            with patch.dict(os.environ, FOURMAT_PRIVATE_MARKERS="EXPLICIT_MARKER"):
                with self.assertRaises(gate.Rejected):
                    gate.inspect(b"EXPLICIT_MARKER",reviewed_path=True)

    def test_adjacent_private_machine_in_ui(self):
        if not (root/"dist-light").is_dir():
            self.skipTest("build dist-light")
        js=next((root/"dist-light/assets").glob("*.js")).read_bytes()
        with patch.dict(os.environ,COMPUTERNAME="Daniel"):
            gate.inspect(js,location="compiled-ui")
            with self.assertRaises(gate.Rejected):
                gate.inspect(js+b'\\nconst host="Daniel";',location="compiled-ui")
        with patch.dict(os.environ,FOURMAT_PRIVATE_MARKERS="Lancellotti"):
            with self.assertRaises(gate.Rejected):
                gate.inspect(js,location="compiled-ui")

    def test_unlisted_exchange(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d)
            (path/"sample.txt").write_text("Conversation interne de recette.", encoding="utf-8")
            with self.assertRaisesRegex(gate.Rejected, "inattendu"):
                gate.resources(path,set(),{})

    def test_export_with_invented_token(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d)/"export.txt"
            path.write_text("https://example.invalid/media?access_token=SYNTHETIC_0123456789",
                            encoding="utf-16")
            with self.assertRaisesRegex(gate.Rejected, "identifiant réseau"):
                gate.inspect_file(path)

    def test_compressed_private_metadata(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d)/"image.png"
            info = PngImagePlugin.PngInfo()
            info.add_text("Author","PersonneFictive4MAT",zip=True)
            Image.new("RGB",(4,3)).save(path,pnginfo=info)
            self.assertNotIn(b"PersonneFictive4MAT",path.read_bytes())
            with self.assertRaisesRegex(gate.Rejected, "identifiant privé"):
                gate.inspect_file(path,["PersonneFictive4MAT"])

    def test_official_supplier(self):
        gate.inspect(b"https://github.com/GyanD/codexffmpeg/releases/tag/9.1")
        with self.assertRaisesRegex(gate.Rejected, "échange interne"):
            gate.inspect(b"https://github.com/GyanD/codexffmpeg discussion OPENAI")

    def test_unlisted_frontend_file(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d)
            (path/"index.js.map").write_text("{}",encoding="utf-8")
            with self.assertRaises(gate.Rejected):
                gate.frontend(path,path)


if __name__ == "__main__":
    unittest.main(verbosity=2)
