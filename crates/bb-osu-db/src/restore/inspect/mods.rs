/// Converts an osu! mods bitmask into human-readable comma-separated acronyms (e.g. "HD, DT").
#[must_use]
pub fn format_mods_bitmask(mods: i32) -> String {
    if mods == 0 {
        return "None".to_string();
    }
    let mut list = Vec::new();
    if mods & 1 != 0 {
        list.push("NF");
    }
    if mods & 2 != 0 {
        list.push("EZ");
    }
    if mods & 4 != 0 {
        list.push("TD");
    }
    if mods & 8 != 0 {
        list.push("HD");
    }
    if mods & 16 != 0 {
        list.push("HR");
    }
    if mods & 32 != 0 {
        list.push("SD");
    }
    if mods & 512 != 0 {
        list.push("NC");
    } else if mods & 64 != 0 {
        list.push("DT");
    }
    if mods & 128 != 0 {
        list.push("RX");
    }
    if mods & 256 != 0 {
        list.push("HT");
    }
    if mods & 1024 != 0 {
        list.push("FL");
    }
    if mods & 2048 != 0 {
        list.push("AT");
    }
    if mods & 4096 != 0 {
        list.push("SO");
    }
    if mods & 8192 != 0 {
        list.push("AP");
    }
    if mods & 16384 != 0 {
        list.push("PF");
    }
    if mods & 1_048_576 != 0 {
        list.push("FI");
    }
    if mods & 33_554_432 != 0 {
        list.push("ScoreV2");
    }
    if list.is_empty() {
        "None".to_string()
    } else {
        list.join(", ")
    }
}
