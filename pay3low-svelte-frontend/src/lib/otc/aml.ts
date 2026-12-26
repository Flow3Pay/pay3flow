export function amlBand(score: number) {
  if (!Number.isInteger(score) || score < 1 || score > 10) return null;
  if (score <= 3) return "Danger";
  if (score <= 7) return "Mistrust";
  return "Safe";
}
