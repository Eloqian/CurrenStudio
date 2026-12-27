Curren-R9 养成推演组件（预编译）
================================

文件
  uaf-search.exe               预编译推演程序
  uaf_shared_r9.onnx           网络（Curren-R9）
  rollout.weights              同一个网络的权重，程序读这一份
  db/umaDB.json、cardDB.json   马娘和支援卡的数值，没有名字
  data-hashes.json             上面四个数据文件的 SHA-256。程序里写着同样的值，对不上就不启动
  *.sha256                     所在文件的 SHA-256
  AI-NOTICE.txt、licenses/     来源和许可

需要
  64 位 Windows，支持 AVX2 的处理器（有 AVX-512 时会用上），微软的 Visual C++ 运行库：
  https://aka.ms/vs/17/release/vc_redist.x64.exe

说明
  由 Curren Studio 作为独立子进程启动，只与主程序交换盘面数据，不联网。
  推演分快速档（fast，每个候选动作最多 1024 局）和完整档（full，最多 4096 局）。
  分数来自模拟器，不保证真实游戏的成绩；db/ 里没有的新卡或马娘会被拒绝。
