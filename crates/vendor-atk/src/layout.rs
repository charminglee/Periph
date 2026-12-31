pub(crate) const ROWS: usize = 5;
pub(crate) const COLS: usize = 15;

#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub name:           &'static str,
    pub row:            usize,
    pub col:            usize,
    pub width_quarters: u8,
}

const fn key(name: &'static str, row: usize, col: usize, width_quarters: u8) -> Key {
    Key {
        name,
        row,
        col,
        width_quarters,
    }
}

// 按物理位置排列，行列对应固件矩阵，跳过默认键表中的 7 个空位。
#[rustfmt::skip]
pub const KEYS: [Key; 68] = [
    key("ESC", 0, 0, 4), key("1", 0, 1, 4), key("2", 0, 2, 4), key("3", 0, 3, 4), key("4", 0, 4, 4),
    key("5", 0, 5, 4), key("6", 0, 6, 4), key("7", 0, 7, 4), key("8", 0, 8, 4), key("9", 0, 9, 4),
    key("0", 0, 10, 4), key("-", 0, 11, 4), key("=", 0, 12, 4), key("BKSP", 0, 13, 8), key("DEL", 0, 14, 4),

    key("TAB", 1, 0, 6), key("Q", 1, 1, 4), key("W", 1, 2, 4), key("E", 1, 3, 4), key("R", 1, 4, 4),
    key("T", 1, 5, 4), key("Y", 1, 6, 4), key("U", 1, 7, 4), key("I", 1, 8, 4), key("O", 1, 9, 4),
    key("P", 1, 10, 4), key("[", 1, 11, 4), key("]", 1, 12, 4), key("\\", 1, 13, 6), key("INS", 1, 14, 4),

    key("CAPS", 2, 0, 7), key("A", 2, 1, 4), key("S", 2, 2, 4), key("D", 2, 3, 4), key("F", 2, 4, 4),
    key("G", 2, 5, 4), key("H", 2, 6, 4), key("J", 2, 7, 4), key("K", 2, 8, 4), key("L", 2, 9, 4),
    key(";", 2, 10, 4), key("'", 2, 12, 4), key("ENTER", 2, 13, 9), key("PGUP", 2, 14, 4),

    key("LSHIFT", 3, 0, 9), key("Z", 3, 1, 4), key("X", 3, 2, 4), key("C", 3, 3, 4), key("V", 3, 4, 4),
    key("B", 3, 5, 4), key("N", 3, 6, 4), key("M", 3, 7, 4), key(",", 3, 8, 4), key(".", 3, 9, 4),
    key("/", 3, 10, 4), key("RSHIFT", 3, 11, 7), key("UP", 3, 13, 4), key("PGDN", 3, 14, 4),

    key("LCTRL", 4, 0, 5), key("LWIN", 4, 1, 5), key("LALT", 4, 2, 5), key("SPACE", 4, 5, 25),
    key("RALT", 4, 9, 4), key("FN", 4, 10, 4), key("RCTRL", 4, 11, 4),
    key("LEFT", 4, 12, 4), key("DOWN", 4, 13, 4), key("RIGHT", 4, 14, 4),
];

#[cfg(test)]
#[path = "tests/layout.rs"]
mod tests;
