import { vi } from "vitest";

/**
 * The rest of the test runs on a machine whose own locale is `host`: what `Intl` formats with when
 * it is asked for a locale it has no data for. The machine is the boundary; `Intl` itself is real.
 */
export function hostLocaleIs(host: string): void {
  const real = Intl;
  const known = (locales: unknown): boolean => real.NumberFormat.supportedLocalesOf(locales as string | string[]).length > 0;
  const hosted = <C extends object>(constructor: C): C =>
    new Proxy(constructor, { construct: (target, [locales, ...rest]) => Reflect.construct(target as never, [known(locales) ? locales : host, ...rest]) });
  vi.stubGlobal(
    "Intl",
    Object.assign(Object.create(real), {
      Collator: hosted(real.Collator),
      DateTimeFormat: hosted(real.DateTimeFormat),
      DurationFormat: hosted(real.DurationFormat),
      ListFormat: hosted(real.ListFormat),
      NumberFormat: hosted(real.NumberFormat),
      PluralRules: hosted(real.PluralRules),
      RelativeTimeFormat: hosted(real.RelativeTimeFormat),
    }),
  );
}

/** The rest of the test runs where `Intl` has no member of this name (an older browser). */
export function intlLacks(member: keyof typeof Intl): void {
  vi.stubGlobal("Intl", Object.assign(Object.create(Intl), { [member]: undefined }));
}
