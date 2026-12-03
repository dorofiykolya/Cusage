cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.8.0"
  sha256 arm:   "2df19bc6dd9c14fa74ebc712a8939c197ad6bf3db40ef284a8c90a971afb6e1e",
         intel: "34cb952bfd84b08472024cfef9b8589efe991a1783a04845cd04f8cfe8635b9e"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
