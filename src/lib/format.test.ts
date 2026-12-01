import { describe, expect, it } from "vitest";
import { addDays, date, parseDecimal, toNum } from "./format";

describe("parseDecimal", () => {
  it.each([
    ["12", 12],
    ["12.5", 12.5],
    ["12,5", 12.5],
    ["1.234,5", 1234.5],
    ["1,234.5", 1234.5],
    ["1,000", 1000],
    ["1.000.000", 1000000],
    [" -3 ", -3],
  ])("%s -> %d", (input, expected) => expect(parseDecimal(input)).toBe(expected));
  it("rejects junk", () => {
    expect(parseDecimal("abc")).toBeNull();
    expect(parseDecimal("")).toBeNull();
    expect(parseDecimal("1e5")).toBeNull();
  });
});

describe("dates", () => {
  it("formats ISO dates as dd/mm/yyyy", () => expect(date("2026-12-01")).toBe("01/12/2026"));
  it("adds days across months", () => expect(addDays("2026-12-30", 3)).toBe("2027-01-02"));
});

it("toNum handles strings and null", () => {
  expect(toNum("1.5")).toBe(1.5);
  expect(toNum(null)).toBe(0);
});
