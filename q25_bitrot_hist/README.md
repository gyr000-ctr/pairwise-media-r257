# q25_bitrot_hist

## 现象与目标

位旋转统计的离线口子现在按位重建整段比特串再逐个比较，几十 MB 的块就要几秒，块与块之间还得把上一块的尾巴拼回去；同一批字换个分块方式，旋转距离的直方图就对不上，一个非法记录还会让整批作废。请交付可被 Rust 宿主直接链接的统计组件：任意分块方式下，合法记录数、被拒绝条数与各旋转距离的计数必须逐项相同，非法记录被拒绝且不影响其后的记录；单核吞吐不低于 2 GB/s，额外常驻不超过 16 MB。不引入第三方 crate。

## 怎么跑

```bash
cd q25_bitrot_hist && cargo test --release --offline -q
cd q25_bitrot_hist && cargo run --release --offline --bin bench
```

- 所属领域：AI Infra 与底层算法
- 子方向：C/C++/Rust 极限性能优化
- 任务类型：功能开发
- 环境可复现等级：无外部依赖（离线）
