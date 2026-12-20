/**
 * Formats an absolute `expiresAt` (epoch seconds or milliseconds, whichever the
 * backend uses) as a short relative hint, e.g. "expires in 6 hours".
 */
export function formatExpiresIn(
  expiresAt: number,
  now: number = Date.now(),
): string {
  const millis = expiresAt < 1e12 ? expiresAt * 1000 : expiresAt;
  const remaining = millis - now;

  if (remaining <= 0) {
    return "expired";
  }

  // Round up so a fresh 1-hour paste reads "1 hour", not "59 minutes".
  const minutes = Math.ceil(remaining / 60_000);

  if (minutes < 1) {
    return "expires in less than a minute";
  }

  if (minutes < 60) {
    return `expires in ${minutes} minute${minutes === 1 ? "" : "s"}`;
  }

  const hours = Math.floor(minutes / 60);

  if (hours < 24) {
    return `expires in ${hours} hour${hours === 1 ? "" : "s"}`;
  }

  const days = Math.floor(hours / 24);

  if (days < 7) {
    return `expires in ${days} day${days === 1 ? "" : "s"}`;
  }

  if (days < 30) {
    const weeks = Math.floor(days / 7);
    return `expires in ${weeks} week${weeks === 1 ? "" : "s"}`;
  }

  const months = Math.floor(days / 30);
  return `expires in ${months} month${months === 1 ? "" : "s"}`;
}
