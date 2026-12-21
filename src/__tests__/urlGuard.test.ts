import { describe, expect, it } from "vitest";
import { checkUrlTemplateLength, encodeUriComponentStrict } from "../lib/urlGuard";

describe("urlGuard", () => {
  it("strictly applies encodeURIComponent for CJK and query meta characters", () => {
    expect(encodeUriComponentStrict("a+b&c=d 万能助手")).toBe(
      "a%2Bb%26c%3Dd%20%E4%B8%87%E8%83%BD%E5%8A%A9%E6%89%8B",
    );
  });

  it("signals exceeds_limit instead of silently truncating long text", () => {
    const tpl = "https://www.google.com/search?udm=50&q={{encoded_text}}";
    const ok = checkUrlTemplateLength(tpl, "Rust Tauri v2", 1800, "vlm_or_ai_bubble");
    expect(ok.status).toBe("ready");

    const huge = "测试超长中文".repeat(60); // 360 chars * 9 = 3240 encoded bytes
    const over = checkUrlTemplateLength(tpl, huge, 1800, "vlm_or_ai_bubble");
    expect(over.status).toBe("exceeds_limit");
    if (over.status === "exceeds_limit") {
      expect(over.encodedLen).toBe(3240);
      expect(over.limit).toBe(1800);
      expect(over.truncatedChars).toBe(200);
      expect(over.fallback).toBe("vlm_or_ai_bubble");
    }
  });
});
