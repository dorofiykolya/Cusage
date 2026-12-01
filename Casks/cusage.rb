cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.1.5"
  sha256 arm:   "f009cfe6c2bd9440281a0b85236e172067795ebf18a1f2632e23c289347e538c",
         intel: "20083560db3415d26e70f8c8762b79e8762253eeeee1811bef31ffba1d6e4e4e"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
