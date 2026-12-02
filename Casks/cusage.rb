cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.1.11"
  sha256 arm:   "05af0faa13047e5700ecdd12daa45a5b5102ad007f781f44dca6a5843d254408",
         intel: "70d932aa24c912b3d44579b73bcce4b606f46ca5241c813ec7d3b76307e95912"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
