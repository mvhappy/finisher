// The package without the shipped catalogues: everything here is plain TypeScript over `Intl`, so
// Node imports it by name with no bundler (`@finisher/i18n/core`): the generator, the gates, and
// any process that reads catalogues from disk. The shipped catalogues are the package's main entry.
export { argumentsOf, localeOfName, mergeAreas, readTranslation, type ArgumentKind, type Catalogue } from "./catalogue.ts";
export { directionOf, type Direction } from "./direction.ts";
export { createI18n, type CatalogueFiles, type I18n, type I18nOptions, type I18nSnapshot, type MessageValue, type PluginCatalogue, type ProblemReason } from "./format.ts";
export { formatters, type Formatters } from "./intl.ts";
export { fallbackChain, isPseudoLocale, PSEUDO_EXPANDED, PSEUDO_LOCALES, PSEUDO_RTL, resolveLocale, SOURCE_LOCALE } from "./locale.ts";
