// A test's clock and randomness are fakes: the clock stands at 2026-01-01T00:00:00Z and the
// randomness is seeded, so every run gives the same values.

function testFixedClock(clock: Clock): Check[] {
  return [assertEqual(clock.nowMs(), 1767225600000), assertEqual(clock.nowMs(), clock.nowMs())];
}

function testSeededIds(rand: Rand, clock: Clock): Check[] {
  const a = rand.uuidV7(clock);
  const b = rand.uuidV7(clock);
  return [assertEqual(rand.uuid(), "cb30d718-36c3-4fa9-bd5e-3bab6b2e4ff2"), assertEqual(a.slice(0, 13), "019b76da-a800"), assertTrue(a < b)];
}
