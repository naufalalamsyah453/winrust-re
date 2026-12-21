import unittest
import winrust_dialog as d

class Protocol(unittest.TestCase):
    def test_unicode_and_multiple(self):
        self.assertEqual(d._request("save","Save",None,"résumé","txt",1,[("Text","*.txt")]),
                         "save\nSave\n\nrésumé\ntxt\n1\nText\n*.txt\n".encode())
        data = "OK 2 2\nC:\\one.txt\nD:\\two é.txt\n".encode()
        self.assertEqual(d._result(data,"multiple",2).filter_index,2)
        with self.assertRaises(ValueError):
            d._result(data,"open",2)
    def test_cancel_and_errors(self):
        self.assertIsNone(d._result(b"CANCEL\n","save",0))
        with self.assertRaises(ValueError):
            d._request("open","a\nb",None,"","",1,[])
        for bad in [b"",b"OK 1 1\n..\\a\n",b"OK 1 2\nC:\\a\n",b"OK 1 1\nC:\\a"]:
            with self.assertRaises(ValueError):
                d._result(bad,"open",0)

class Integration(unittest.TestCase):
    def test_preflight(self):
        from winrust_tk import _options
        self.assertIsNone(_options("open", {"filetypes":[("Code","*.py?")]}))
        self.assertIsNone(_options("save", {"confirmoverwrite":False}))
        self.assertIsNone(_options("open", {"initialdir":r"\\server\share"}))
        self.assertEqual(_options("open", {"multiple":True,"filetypes":[("Code",(".py",".pyw"))]})["filters"],[("Code","*.py;*.pyw")])

    def test_real_tk_classes(self):
        from tkinter import filedialog
        from unittest.mock import patch
        import winrust_tk
        original = filedialog.Open.show
        with patch.object(d, "choose", return_value=d.Selection((r"C:\résumé.txt",),1)) as picker:
            with winrust_tk.enabled(__file__):
                self.assertEqual(filedialog.askopenfilename(),r"C:\résumé.txt")
                self.assertEqual(filedialog.askopenfilenames(),(r"C:\résumé.txt",))
                self.assertEqual(filedialog.asksaveasfilename(),r"C:\résumé.txt")
                picker.return_value = None
                self.assertEqual(filedialog.askdirectory(),"")
                self.assertEqual(filedialog.askopenfilenames(),())
                self.assertEqual(picker.call_count,5)
            self.assertIs(filedialog.Open.show,original)

    def test_idle_open_save_and_veto(self):
        import idlelib.iomenu as io
        from tkinter import filedialog
        from unittest.mock import patch
        import winrust_tk
        options = dict(filetypes=io.IOBinding.filetypes, initialdir=r"C:\Users", initialfile="example.py")
        with patch.object(d, "choose", return_value=d.Selection((r"C:\example.py",),1)) as picker:
            with winrust_tk.enabled(__file__, accept=lambda selected: False):
                self.assertEqual(filedialog.Open(**options).show(),"")
                self.assertEqual(picker.call_args.kwargs["mode"],"open")
                self.assertIn("*.py", picker.call_args.kwargs["filters"][0][1])
                self.assertEqual(filedialog.SaveAs(**options,defaultextension=".py").show(),"")
                self.assertEqual(picker.call_args.kwargs["extension"],"py")

class WindowsBinary(unittest.TestCase):
    @unittest.skipUnless(d.os.name == "nt", "Windows broker build")
    def test_request_against_installed_format(self):
        exe = d.Path(__file__).resolve().parents[2] / "target/release/winrust-dialog-compat.exe"
        def check(data):
            return d.subprocess.run([str(exe),"--check-request-v1"], input=data, capture_output=True, timeout=10)
        data = d._request("save","Save",None,"résumé","txt",2,[("Images","*.gif"),("Text","*.txt")])
        self.assertEqual(check(data).stdout.strip(), b"VALID 2 2")
        self.assertEqual(check(data.replace(b"*.txt", b"bad")).returncode,2)
        self.assertEqual(check(b"x"*65537).returncode,2)
