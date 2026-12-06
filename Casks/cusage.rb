cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.14.4"
  sha256 arm:   "6b80a784310896845516bceb1210704f58fa408fca3eb4dd904fed2f3e8d4a55",
         intel: "e54ac8ada69ccfd0ce5212d53c02e4e6f5c2b8229d00fddb384bb3a1b4de4929"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
