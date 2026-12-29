fn main() {
    // アイコンだけを差し替えたときも、exe に埋め込み直す。
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build();
}
