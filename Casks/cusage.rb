cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.12.1"
  sha256 arm:   "ca797e7ef39d0a8084f50ff6bb2a1c91ce248658cef4ff1f8a7325c807dd5c39",
         intel: "fd65f254d3d9dc84bd8a3ef2834273ea635afbe891e3bab848069e403b412561"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
