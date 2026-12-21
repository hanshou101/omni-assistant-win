import type { UrlExpansionOutcome } from "../types/protocol";

export function encodeUriComponentStrict(input: string): string {
  return encodeURIComponent(input);
}

export function checkUrlTemplateLength(
  template: string,
  rawText: string,
  maxEncodedChars: number,
  fallback?: string,
): UrlExpansionOutcome {
  const encoded = encodeUriComponentStrict(rawText);
  if (template.includes("{{encoded_text}}") && encoded.length > maxEncodedChars) {
    let acc = "";
    let used = 0;
    let keptChars = 0;
    for (const ch of rawText) {
      const piece = encodeUriComponentStrict(ch);
      if (used + piece.length > maxEncodedChars) break;
      acc += ch;
      used += piece.length;
      keptChars += 1;
    }
    const truncatedEncoded = encodeUriComponentStrict(acc);
    return {
      status: "exceeds_limit",
      encodedLen: encoded.length,
      limit: maxEncodedChars,
      rawChars: Array.from(rawText).length,
      truncatedChars: keptChars,
      truncatedUrl: template.replaceAll("{{encoded_text}}", truncatedEncoded),
      baseUrl: template.replaceAll("{{encoded_text}}", ""),
      fallback,
    };
  }
  return {
    status: "ready",
    url: template.replaceAll("{{encoded_text}}", encoded),
    encodedLen: encoded.length,
  };
}
