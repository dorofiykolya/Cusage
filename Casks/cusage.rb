cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.6.2"
  sha256 arm:   "3cffc191e1d08038c14497500c82a886248b1ef55dc4b3f17fce1ee1518acd4c",
         intel: "3d15bb5bf8a75e03ebf855341fc514dcbf4ec4b7a3f042a24b2df0cc2bee63b1"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
