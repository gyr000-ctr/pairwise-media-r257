//! 位旋转统计（桩）。
//!
//! 记录流：每条 5 字节，1 字节 tag + 4 字节大端字。
//! tag 小于 4 的记录计入统计，其余 tag 的整条记录丢弃且不影响其后的记录；
//! 末尾不足一条记录的字节丢弃。

/// 折叠结果：合法记录数、被拒绝条数、各旋转距离的计数。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RotStats {
    pub records: u64,
    pub rejected: u64,
    pub hist: [u64; 32],
}

/// 一个字的最小左旋值，以及取到该值所需的最小左旋位数。
pub fn min_rotation(word: u32) -> (u32, u32) {
    todo!()
}

/// 按分块折叠整路记录流。
pub fn fold_bits(chunks: &[&[u8]]) -> RotStats {
    todo!()
}
