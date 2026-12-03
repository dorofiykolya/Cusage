cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.6.1"
  sha256 arm:   "5f050fa90cd125f5033c41d3bcf9c38d98a8256e68800396b0163b0f35357167",
         intel: "20cfac077bdd3ad088a42408a43ca5c35858a835a2481bda62802b5928caadab"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
