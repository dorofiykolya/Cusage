cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.1.2"
  sha256 arm:   "293e79b05030696db47bc22064928c85290c838cf677defd4f8025d49ed01c6d",
         intel: "5a4d863894807b5b1a96291f67ba1343e90ab5c34335118e7bdd83973cdfe043"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
