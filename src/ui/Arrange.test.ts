import { expect, test } from "vitest";
import { tidy } from "./Arrange";

test("el orden guardado sobrevive a tarjetas nuevas, repetidas o que ya no están", () => {
  const fallback = [["a", "b"], ["c", "d"]];
  expect(tidy([["c", "a", "x"], ["a"]], fallback, ["a", "b", "c", "d"])).toEqual([["c", "a", "b"], ["d"]]);
  expect(tidy([["d", "c", "b", "a"]], fallback, ["a", "b", "c"])).toEqual([["c", "b", "a"], []]);
  expect(tidy(fallback, fallback, ["a", "b", "c", "d"])).toEqual(fallback);
});
