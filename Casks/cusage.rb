cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.1.3"
  sha256 arm:   "8a02801b717e924a50c8b8d4a4afb66cf1646473487543fb3545975a453d3c05",
         intel: "58f06f8da5cc9a24bf4c3041fa31365e690003c8f91559197c90b0005243c23e"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
