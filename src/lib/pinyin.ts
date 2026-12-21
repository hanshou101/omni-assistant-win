// Lightweight zero-dependency Pinyin initials table for common Chinese UI/command characters
const PINYIN_INITIALS: Record<string, string> = {
  万: "w", 能: "n", 助: "z", 手: "s", 搜: "s", 索: "s", 双: "s", 引: "y", 擎: "q", 对: "d",
  比: "b", 纯: "c", 网: "w", 页: "y", 提: "t", 问: "w", 检: "j", 查: "c", 不: "b", 贰: "e",
  过: "g", 收: "s", 入: "r", 资: "z", 讯: "x", 件: "j", 箱: "x", 归: "g", 档: "d", 选: "x",
  中: "z", 文: "w", 完: "w", 整: "z", 路: "l", 径: "j", 复: "f", 制: "z", 目: "m", 录: "l",
  打: "d", 开: "k", 终: "z", 端: "d", 置: "z", 顶: "d", 取: "q", 消: "x", 当: "d", 前: "q",
  窗: "c", 口: "k", 洗: "x", 净: "j", 剪: "j", 贴: "t", 板: "b", 本: "b", 驾: "j", 驶: "s",
  舱: "c", 游: "y", 标: "b", 像: "x", 素: "s", 色: "s", 值: "z", 离: "l", 线: "x", 字: "z",
  看: "k", 图: "t", 答: "d", 公: "g", 式: "s", 转: "z", 智: "z", 吸: "x", 框: "k", 截: "j",
  并: "b", 二: "e", 维: "w", 码: "m", 识: "s", 别: "b", 片: "p", 压: "y", 缩: "s", 多: "d",
  模: "m", 态: "t", 处: "c", 理: "l", 番: "f", 茄: "q", 钟: "z", 切: "q", 换: "h", 编: "b",
  辑: "j", 配: "p", 设: "s", 右: "y", 键: "j", 菜: "c", 单: "d", 桥: "q", 接: "j", 翻: "f",
  译: "y", 附: "f", 库: "k", 系: "x", 统: "t", 桌: "z", 面: "m", 超: "c", 级: "j",
};

export function toPinyinInitials(text: string): string {
  let out = "";
  for (const ch of text) {
    if (PINYIN_INITIALS[ch]) {
      out += PINYIN_INITIALS[ch];
    } else if (/[a-zA-Z0-9]/.test(ch)) {
      out += ch.toLowerCase();
    }
  }
  return out;
}

/**
 * Returns a positive match score if `query` matches `target` directly, via pinyin initials,
 * or via ordered fuzzy subsequence; returns 0 if no match.
 */
export function fuzzyScore(target: string, query: string): number {
  const q = query.trim().toLowerCase();
  if (!q) return 1;

  const lower = target.toLowerCase();
  if (lower === q) return 120;
  if (lower.startsWith(q)) return 100;
  if (lower.includes(q)) return 80;

  const initials = toPinyinInitials(target);
  if (initials === q) return 95;
  if (initials.startsWith(q)) return 85;
  if (initials.includes(q)) return 65;

  // Ordered subsequence match on lower text or pinyin initials
  const subRaw = subsequenceScore(lower, q);
  const subPy = subsequenceScore(initials, q);
  return Math.max(subRaw, subPy);
}

function subsequenceScore(haystack: string, needle: string): number {
  let hi = 0;
  let ni = 0;
  let consecutive = 0;
  let maxConsecutive = 0;

  while (hi < haystack.length && ni < needle.length) {
    if (haystack[hi] === needle[ni]) {
      ni += 1;
      consecutive += 1;
      if (consecutive > maxConsecutive) maxConsecutive = consecutive;
    } else {
      consecutive = 0;
    }
    hi += 1;
  }

  if (ni < needle.length) return 0;
  return 30 + Math.min(25, maxConsecutive * 5);
}
