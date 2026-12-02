namespace DeepSeekFloat
{
    internal static class Brand
    {
        internal const string LegacyName = "DeepSeek-Reflex";
        internal const string PocketName = "pocketAI";
        internal const string Name = PocketName;
        internal const string Repository = "https://github.com/DOIT-Ben/" + PocketName;
        internal const string Executable = PocketName + ".exe";
        internal const string LegacyExecutable = LegacyName + ".exe";
        internal static bool IsExecutable(string name) { return name == Executable || name == LegacyExecutable; }
    }
}
