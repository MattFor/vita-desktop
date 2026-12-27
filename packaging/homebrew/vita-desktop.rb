# packages.yml fills in @VERSION@ and @SHA256@ and pushes it to MattFor/homebrew-tap
cask "vita-desktop" do
  version "@VERSION@"
  sha256 "@SHA256@"

  url "https://github.com/MattFor/vita-desktop/releases/download/v#{version}/vita-desktop-macos.dmg",
      verified: "github.com/MattFor/vita-desktop/"
  name "Vita Desktop"
  desc "File explorer, screen and controls for a modded PlayStation Vita"
  homepage "https://vita.mattfor.com/"

  depends_on macos: :sonoma

  app "Vita Desktop.app"

  zap trash: [
    "~/Library/Application Support/vita-desktop",
    "~/Library/Caches/vita-desktop",
  ]

  caveats <<~EOS
    Vita Desktop is not signed or notarised by Apple, so macOS refuses its first start.
    After that, open System Settings, Privacy & Security, and click Open Anyway.
  EOS
end
