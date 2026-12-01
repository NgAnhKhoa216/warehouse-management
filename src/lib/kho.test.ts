import { describe, expect, it } from "vitest";
import { fmt, norm, round3 } from "./kho";

describe("kho helpers", () => {
  it("searches without accents", () => {
    expect(norm("Nước suối Đà Lạt")).toBe("nuoc suoi da lat");
    expect(norm("Bánh mì que").includes(norm("banh mi"))).toBe(true);
  });
  it("formats quantities the Vietnamese way", () => {
    expect(fmt(1234.5)).toBe("1.234,5");
    expect(fmt(null)).toBe("–");
    expect(round3(0.1 + 0.2)).toBe(0.3);
  });
});
