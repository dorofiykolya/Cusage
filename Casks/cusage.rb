cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.14.3"
  sha256 arm:   "1d813fe09fe84a933ebf535ce07c4e8b07f63b4a081c3d778373b0f09c3f9a2f",
         intel: "26f128fcda33e69b0564e90b91c799798119aa7d768b3fc3a6bbca6e5b99d7bb"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
