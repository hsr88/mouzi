using System.Globalization;
using System.Text.Json;

namespace Mouzi.ExplorerExtension;

internal sealed class ExplorerStrings
{
    private const string DefaultLanguage = "en";
    private const string ResourcePrefix = "Mouzi.ExplorerExtension.Locales.";
    private const string ResourceSuffix = ".json";
    private static readonly Lazy<Dictionary<string, Dictionary<string, string>>> Packs = new(LoadPacks);

    private readonly Dictionary<string, string> _strings;
    private readonly CultureInfo _culture;

    private ExplorerStrings(string language, Dictionary<string, string> strings)
    {
        _culture = CultureInfo.GetCultureInfo(language);
        _strings = strings;
    }

    internal static ExplorerStrings ForLanguage(string? language)
    {
        var packs = Packs.Value;
        if (language is not null && packs.TryGetValue(language, out var strings))
        {
            return new ExplorerStrings(language, strings);
        }

        return new ExplorerStrings(DefaultLanguage, packs[DefaultLanguage]);
    }

    internal string this[string key] => _strings.TryGetValue(key, out var value)
        ? value
        : Packs.Value[DefaultLanguage][key];

    internal string GetLocalizedText(string key, params object[] arguments) =>
        string.Format(_culture, this[key], arguments);

    private static Dictionary<string, Dictionary<string, string>> LoadPacks()
    {
        var assembly = typeof(ExplorerStrings).Assembly;
        var packs = new Dictionary<string, Dictionary<string, string>>(StringComparer.OrdinalIgnoreCase);
        foreach (var resource in assembly.GetManifestResourceNames())
        {
            if (!resource.StartsWith(ResourcePrefix, StringComparison.Ordinal)
                || !resource.EndsWith(ResourceSuffix, StringComparison.Ordinal))
            {
                continue;
            }

            using var stream = assembly.GetManifestResourceStream(resource)!;
            var language = resource[ResourcePrefix.Length..^ResourceSuffix.Length];
            packs[language] = JsonSerializer.Deserialize<Dictionary<string, string>>(stream)!;
        }

        return packs;
    }
}
