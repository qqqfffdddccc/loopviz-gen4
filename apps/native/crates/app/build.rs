//! На Windows вшивает в loopviz.exe значок и сведения о программе; на других системах ничего не делает.

fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icon/loopviz.ico");
        res.set("ProductName", "LoopViz");
        res.set("FileDescription", "LoopViz — ролик из музыкального лупа");
        res.set("LegalCopyright", "GPL-3.0");
        res.compile().expect("ресурсы Windows");
    }
}
